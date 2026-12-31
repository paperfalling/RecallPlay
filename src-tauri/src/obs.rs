use std::{
    fmt,
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tungstenite::{client, stream::MaybeTlsStream, Message, WebSocket};

use crate::settings::AppSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ObsConnectionStatus {
    Disconnected,
    Connected,
    Error,
}

#[derive(Debug)]
pub enum ObsError {
    Transport(String),
    Protocol(String),
    Request(String),
}

impl ObsError {
    pub fn is_transport(&self) -> bool {
        matches!(self, Self::Transport(_))
    }
}

impl fmt::Display for ObsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(message) | Self::Protocol(message) | Self::Request(message) => {
                formatter.write_str(message)
            }
        }
    }
}

pub struct ObsClient {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    next_request_id: u64,
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(3);
const EVENT_READ_TIMEOUT: Duration = Duration::from_secs(15);

impl ObsClient {
    pub fn connect(settings: &AppSettings) -> Result<Self, ObsError> {
        let host = settings.obs_host.trim();
        let port = settings.obs_port;
        let endpoint = format!("ws://{host}:{port}");
        let addr = (host, port)
            .to_socket_addrs()
            .map_err(|error| {
                ObsError::Transport(format!("无法解析 OBS 地址（{host}:{port}）：{error}"))
            })?
            .next()
            .ok_or_else(|| ObsError::Transport(format!("无法解析 OBS 地址（{host}:{port}）")))?;

        let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|error| {
            ObsError::Transport(format!("无法连接 OBS WebSocket（{endpoint}）：{error}"))
        })?;
        let _ = stream.set_read_timeout(Some(DEFAULT_READ_TIMEOUT));
        let _ = stream.set_write_timeout(Some(DEFAULT_READ_TIMEOUT));

        let (mut socket, _) = client(endpoint.as_str(), MaybeTlsStream::Plain(stream)).map_err(
            |error| ObsError::Transport(format!("OBS WebSocket 握手失败（{endpoint}）：{error}")),
        )?;

        set_read_timeout(&mut socket, DEFAULT_READ_TIMEOUT)?;
        let hello = read_json(&mut socket)?;
        if hello["op"].as_u64() != Some(0) {
            return Err(ObsError::Protocol("OBS 返回了无效的握手消息。".into()));
        }

        let authentication = hello["d"]["authentication"].as_object().map(|auth| {
            let challenge = auth["challenge"].as_str().unwrap_or_default();
            let salt = auth["salt"].as_str().unwrap_or_default();
            authenticate(&settings.obs_password, salt, challenge)
        });

        let identify = json!({
            "op": 1,
            "d": {
                "rpcVersion": 1,
                "authentication": authentication,
                "eventSubscriptions": 64
            }
        });
        send_json(&mut socket, identify)?;

        let identified = read_json(&mut socket)?;
        if identified["op"].as_u64() != Some(2) {
            return Err(ObsError::Protocol(
                "OBS WebSocket 认证失败，请检查端口和密码。".into(),
            ));
        }

        Ok(Self {
            socket,
            next_request_id: 1,
        })
    }

    pub fn request(&mut self, request_type: &str, request_data: Value) -> Result<Value, ObsError> {
        set_read_timeout(&mut self.socket, DEFAULT_READ_TIMEOUT)?;
        let request_id = self.send_request(request_type, request_data)?;

        loop {
            let message = read_json(&mut self.socket)?;
            if message["op"].as_u64() != Some(7)
                || message["d"]["requestId"].as_str() != Some(&request_id)
            {
                continue;
            }

            let status = &message["d"]["requestStatus"];
            if status["result"].as_bool() != Some(true) {
                return Err(obs_error(request_type, status));
            }

            return Ok(message["d"]["responseData"].clone());
        }
    }

    pub fn request_until_event(
        &mut self,
        request_type: &str,
        request_data: Value,
        event_type: &str,
    ) -> Result<Value, ObsError> {
        set_read_timeout(&mut self.socket, EVENT_READ_TIMEOUT)?;
        let request_id = self.send_request(request_type, request_data)?;
        let mut request_succeeded = false;
        let mut event_data = None;

        let result = loop {
            let message = match read_json(&mut self.socket) {
                Ok(value) => value,
                Err(error) => break Err(error),
            };
            match message["op"].as_u64() {
                Some(5) if message["d"]["eventType"].as_str() == Some(event_type) => {
                    if request_succeeded {
                        break Ok(message["d"]["eventData"].clone());
                    }
                    event_data = Some(message["d"]["eventData"].clone());
                }
                Some(7) if message["d"]["requestId"].as_str() == Some(&request_id) => {
                    let status = &message["d"]["requestStatus"];
                    if status["result"].as_bool() != Some(true) {
                        break Err(obs_error(request_type, status));
                    }
                    request_succeeded = true;
                    if let Some(event_data) = event_data {
                        break Ok(event_data);
                    }
                }
                _ => {}
            }
        };

        let _ = set_read_timeout(&mut self.socket, DEFAULT_READ_TIMEOUT);
        result
    }

    pub fn get_record_directory(&mut self) -> Result<String, ObsError> {
        let data = self.request("GetRecordDirectory", json!({}))?;
        data["recordDirectory"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| ObsError::Protocol("OBS 未返回有效的录像目录。".into()))
    }

    pub fn split_record_file(&mut self) -> Result<(), ObsError> {
        match self.request("SplitRecordFile", json!({})) {
            Ok(_) => Ok(()),
            Err(ObsError::Request(detail)) => Err(ObsError::Request(format!(
                "当前 OBS 无法分割录像文件（请确认正在录制且 OBS 版本支持 SplitRecordFile）：{detail}"
            ))),
            Err(error) => Err(error),
        }
    }

    fn send_request(
        &mut self,
        request_type: &str,
        request_data: Value,
    ) -> Result<String, ObsError> {
        let request_id = format!("recallplay-{}", self.next_request_id);
        self.next_request_id += 1;

        send_json(
            &mut self.socket,
            json!({
                "op": 6,
                "d": {
                    "requestType": request_type,
                    "requestId": request_id,
                    "requestData": request_data
                }
            }),
        )?;

        Ok(request_id)
    }
}

fn set_read_timeout(
    socket: &mut WebSocket<MaybeTlsStream<TcpStream>>,
    timeout: Duration,
) -> Result<(), ObsError> {
    match socket.get_mut() {
        MaybeTlsStream::Plain(stream) => stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| ObsError::Transport(format!("无法设置 OBS 响应超时：{error}"))),
        _ => Ok(()),
    }
}

fn authenticate(password: &str, salt: &str, challenge: &str) -> String {
    let mut first_hash = Sha256::new();
    first_hash.update(format!("{password}{salt}"));
    let secret = STANDARD.encode(first_hash.finalize());

    let mut second_hash = Sha256::new();
    second_hash.update(format!("{secret}{challenge}"));
    STANDARD.encode(second_hash.finalize())
}

fn send_json(
    socket: &mut WebSocket<MaybeTlsStream<TcpStream>>,
    value: Value,
) -> Result<(), ObsError> {
    socket
        .send(Message::Text(value.to_string().into()))
        .map_err(|error| ObsError::Transport(format!("向 OBS 发送消息失败：{error}")))
}

fn read_json(socket: &mut WebSocket<MaybeTlsStream<TcpStream>>) -> Result<Value, ObsError> {
    loop {
        let message = socket
            .read()
            .map_err(|error| ObsError::Transport(format!("读取 OBS 响应失败：{error}")))?;
        match message {
            Message::Text(text) => {
                return serde_json::from_str(&text)
                    .map_err(|error| ObsError::Protocol(format!("OBS 返回了无效 JSON：{error}")));
            }
            Message::Binary(data) => {
                return serde_json::from_slice(&data).map_err(|error| {
                    ObsError::Protocol(format!("OBS 返回了无效二进制消息：{error}"))
                });
            }
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => continue,
            Message::Close(_) => {
                return Err(ObsError::Transport("OBS 关闭了 WebSocket 连接。".into()));
            }
        }
    }
}

fn obs_error(request_type: &str, status: &Value) -> ObsError {
    let comment = status["comment"].as_str().unwrap_or("OBS 未提供详情");
    ObsError::Request(format!("OBS 执行 {request_type} 失败：{comment}"))
}
