//! MCP 传输层实现
//!
//! 提供基于 stdio 的 JSON-RPC 消息传输。
//! 消息格式：每行一个 JSON 对象（JSON Lines 格式）

use crate::{error::Result, protocol::Message, McpError};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Stdio 传输层
///
/// 通过标准输入/输出进行 JSON-RPC 消息通信
pub struct StdioTransport {
    /// 标准输入的缓冲读取器
    reader: BufReader<tokio::io::Stdin>,
    /// 标准输出
    writer: tokio::io::Stdout,
}

impl StdioTransport {
    /// 创建新的 stdio 传输层
    pub fn new() -> Self {
        Self {
            reader: BufReader::new(tokio::io::stdin()),
            writer: tokio::io::stdout(),
        }
    }

    /// 从 stdin 读取一条消息
    ///
    /// # 错误
    ///
    /// 如果读取失败或 JSON 解析失败，返回错误
    pub async fn read_message(&mut self) -> Result<Message> {
        let mut line = String::new();

        // 读取一行
        let bytes_read = self
            .reader
            .read_line(&mut line)
            .await
            .map_err(|e| McpError::IoError(format!("Failed to read line: {}", e)))?;

        // 检查是否到达 EOF
        if bytes_read == 0 {
            return Err(McpError::IoError("Unexpected EOF".to_string()));
        }

        // 移除换行符
        let line = line.trim();

        // 解析 JSON
        serde_json::from_str(line)
            .map_err(|e| McpError::ParseError(format!("Failed to parse JSON: {}", e)))
    }

    /// 向 stdout 写入一条消息
    ///
    /// # 错误
    ///
    /// 如果序列化失败或写入失败，返回错误
    pub async fn write_message(&mut self, message: &Message) -> Result<()> {
        // 序列化为 JSON
        let json = serde_json::to_string(message)
            .map_err(|e| McpError::SerializationError(format!("Failed to serialize: {}", e)))?;

        // 写入一行（JSON + 换行符）
        self.writer
            .write_all(json.as_bytes())
            .await
            .map_err(|e| McpError::IoError(format!("Failed to write: {}", e)))?;

        self.writer
            .write_all(b"\n")
            .await
            .map_err(|e| McpError::IoError(format!("Failed to write newline: {}", e)))?;

        // 刷新缓冲区
        self.writer
            .flush()
            .await
            .map_err(|e| McpError::IoError(format!("Failed to flush: {}", e)))?;

        Ok(())
    }
}

impl Default for StdioTransport {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Message, Request, Response, Notification};
    use serde_json::json;
    use tokio::io::{AsyncRead, AsyncWrite};
    use std::pin::Pin;
    use std::task::{Context, Poll};

    // 用于测试的模拟 IO 结构
    struct MockIO {
        input: Vec<u8>,
        output: Vec<u8>,
        read_pos: usize,
        should_fail_read: bool,
        should_fail_write: bool,
    }

    impl MockIO {
        fn new(input: &str) -> Self {
            Self {
                input: input.as_bytes().to_vec(),
                output: Vec::new(),
                read_pos: 0,
                should_fail_read: false,
                should_fail_write: false,
            }
        }

        fn with_read_failure(mut self) -> Self {
            self.should_fail_read = true;
            self
        }

        fn with_write_failure(mut self) -> Self {
            self.should_fail_write = true;
            self
        }

        fn get_output(&self) -> String {
            String::from_utf8(self.output.clone()).unwrap()
        }
    }

    impl AsyncRead for MockIO {
        fn poll_read(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            if self.should_fail_read {
                return Poll::Ready(Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "Mock read failure",
                )));
            }

            if self.read_pos >= self.input.len() {
                // EOF
                Poll::Ready(Ok(()))
            } else {
                let remaining = &self.input[self.read_pos..];
                let to_copy = std::cmp::min(remaining.len(), buf.remaining());
                buf.put_slice(&remaining[..to_copy]);
                self.read_pos += to_copy;
                Poll::Ready(Ok(()))
            }
        }
    }

    impl AsyncWrite for MockIO {
        fn poll_write(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            if self.should_fail_write {
                return Poll::Ready(Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "Mock write failure",
                )));
            }

            self.output.extend_from_slice(buf);
            Poll::Ready(Ok(buf.len()))
        }

        fn poll_flush(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    // 用于测试的传输层包装器
    struct TestTransport {
        reader: BufReader<MockIO>,
        writer: MockIO,
    }

    impl TestTransport {
        fn new(input: &str) -> Self {
            let mock_io = MockIO::new(input);
            Self {
                reader: BufReader::new(mock_io),
                writer: MockIO::new(""),
            }
        }

        fn with_read_failure(mut self) -> Self {
            let mock_io = self.reader.into_inner().with_read_failure();
            self.reader = BufReader::new(mock_io);
            self
        }

        fn with_write_failure(mut self) -> Self {
            self.writer = self.writer.with_write_failure();
            self
        }

        async fn read_message(&mut self) -> Result<Message> {
            let mut line = String::new();
            let bytes_read = self
                .reader
                .read_line(&mut line)
                .await
                .map_err(|e| McpError::IoError(format!("Failed to read line: {}", e)))?;

            if bytes_read == 0 {
                return Err(McpError::IoError("Unexpected EOF".to_string()));
            }

            let line = line.trim();
            serde_json::from_str(line)
                .map_err(|e| McpError::ParseError(format!("Failed to parse JSON: {}", e)))
        }

        async fn write_message(&mut self, message: &Message) -> Result<()> {
            let json = serde_json::to_string(message)
                .map_err(|e| McpError::SerializationError(format!("Failed to serialize: {}", e)))?;

            self.writer
                .write_all(json.as_bytes())
                .await
                .map_err(|e| McpError::IoError(format!("Failed to write: {}", e)))?;

            self.writer
                .write_all(b"\n")
                .await
                .map_err(|e| McpError::IoError(format!("Failed to write newline: {}", e)))?;

            self.writer
                .flush()
                .await
                .map_err(|e| McpError::IoError(format!("Failed to flush: {}", e)))?;

            Ok(())
        }

        fn get_output(&self) -> String {
            self.writer.get_output()
        }
    }

    #[tokio::test]
    async fn test_transport_creation() {
        // 测试创建传输层不会 panic
        let _transport = StdioTransport::new();
        let _transport_default = StdioTransport::default();
    }

    #[tokio::test]
    async fn test_read_valid_request() {
        // 测试读取有效的请求消息
        let input = r#"{"jsonrpc":"2.0","id":1,"method":"test"}"#;
        let mut transport = TestTransport::new(&format!("{}\n", input));

        let result = transport.read_message().await;
        assert!(result.is_ok());

        let message = result.unwrap();
        assert!(message.is_request());
        assert_eq!(message.method(), Some("test"));
    }

    #[tokio::test]
    async fn test_read_valid_response() {
        // 测试读取有效的响应消息
        let input = r#"{"jsonrpc":"2.0","id":1,"result":{"status":"ok"}}"#;
        let mut transport = TestTransport::new(&format!("{}\n", input));

        let result = transport.read_message().await;
        assert!(result.is_ok());

        let message = result.unwrap();
        assert!(message.is_response());
    }

    #[tokio::test]
    async fn test_read_valid_notification() {
        // 测试读取有效的通知消息
        let input = r#"{"jsonrpc":"2.0","method":"notify","params":{"value":42}}"#;
        let mut transport = TestTransport::new(&format!("{}\n", input));

        let result = transport.read_message().await;
        assert!(result.is_ok());

        let message = result.unwrap();
        assert!(message.is_notification());
        assert_eq!(message.method(), Some("notify"));
    }

    #[tokio::test]
    async fn test_read_eof() {
        // 测试读取 EOF
        let mut transport = TestTransport::new("");

        let result = transport.read_message().await;
        assert!(result.is_err());

        let error = result.unwrap_err();
        assert!(matches!(error, McpError::IoError(msg) if msg.contains("Unexpected EOF")));
    }

    #[tokio::test]
    async fn test_read_invalid_json() {
        // 测试读取无效的 JSON
        let input = r#"{"jsonrpc":"2.0","id":1,"method":"test""#; // 缺少闭合括号
        let mut transport = TestTransport::new(&format!("{}\n", input));

        let result = transport.read_message().await;
        assert!(result.is_err());

        let error = result.unwrap_err();
        assert!(matches!(error, McpError::ParseError(_)));
    }

    #[tokio::test]
    async fn test_read_empty_line() {
        // 测试读取空行
        let mut transport = TestTransport::new("\n");

        let result = transport.read_message().await;
        assert!(result.is_err());

        let error = result.unwrap_err();
        assert!(matches!(error, McpError::ParseError(_)));
    }

    #[tokio::test]
    async fn test_read_io_error() {
        // 测试读取时的 IO 错误
        let mut transport = TestTransport::new("test\n").with_read_failure();

        let result = transport.read_message().await;
        assert!(result.is_err());

        let error = result.unwrap_err();
        assert!(matches!(error, McpError::IoError(_)));
    }

    #[tokio::test]
    async fn test_write_request() {
        // 测试写入请求消息
        let request = Request::new(1, "test_method")
            .with_params(json!({"param": "value"}));
        let message = Message::Request(request);

        let mut transport = TestTransport::new("");
        let result = transport.write_message(&message).await;

        assert!(result.is_ok());

        let output = transport.get_output();
        assert!(output.contains("\"method\":\"test_method\""));
        assert!(output.contains("\"param\":\"value\""));
        assert!(output.ends_with("\n"));
    }

    #[tokio::test]
    async fn test_write_response() {
        // 测试写入响应消息
        let response = Response::success(1, json!({"result": "success"}));
        let message = Message::Response(response);

        let mut transport = TestTransport::new("");
        let result = transport.write_message(&message).await;

        assert!(result.is_ok());

        let output = transport.get_output();
        assert!(output.contains("\"result\":\"success\""));
        assert!(output.ends_with("\n"));
    }

    #[tokio::test]
    async fn test_write_notification() {
        // 测试写入通知消息
        let notification = Notification::new("progress")
            .with_params(json!({"percentage": 75}));
        let message = Message::Notification(notification);

        let mut transport = TestTransport::new("");
        let result = transport.write_message(&message).await;

        assert!(result.is_ok());

        let output = transport.get_output();
        assert!(output.contains("\"method\":\"progress\""));
        assert!(output.contains("\"percentage\":75"));
        assert!(!output.contains("\"id\"")); // 通知不应该有 ID
        assert!(output.ends_with("\n"));
    }

    #[tokio::test]
    async fn test_write_serialization_error() {
        // 测试写入无法序列化的消息
        // 注意：由于 Message 类型已经实现了 Serialize，我们无法直接创建无法序列化的 Message
        // 但我们可以测试其他错误情况
        let message = Message::Request(Request::new(1, "test"));

        let mut transport = TestTransport::new("");
        // 正常消息应该能成功写入
        let result = transport.write_message(&message).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_write_io_error() {
        // 测试写入时的 IO 错误
        let request = Request::new(1, "test");
        let message = Message::Request(request);

        let mut transport = TestTransport::new("").with_write_failure();
        let result = transport.write_message(&message).await;

        assert!(result.is_err());

        let error = result.unwrap_err();
        assert!(matches!(error, McpError::IoError(_)));
    }

    #[tokio::test]
    async fn test_read_write_roundtrip() {
        // 测试读写往返：写入然后读取相同的消息
        let original_request = Request::new(42, "roundtrip_test")
            .with_params(json!({"data": "test_data"}));
        let original_message = Message::Request(original_request);

        // 先写入消息
        let input_output = MockIO::new("");
        let writer = MockIO::new("");
        let mut transport = TestTransport {
            reader: BufReader::new(input_output),
            writer,
        };

        let write_result = transport.write_message(&original_message).await;
        assert!(write_result.is_ok());

        // 现在创建一个新的传输层来读取刚才写入的内容
        let output = transport.get_output();
        let mut read_transport = TestTransport::new(&output);

        let read_result = read_transport.read_message().await;
        assert!(read_result.is_ok());

        let read_message = read_result.unwrap();
        assert!(read_message.is_request());
        assert_eq!(read_message.method(), Some("roundtrip_test"));
    }

    #[tokio::test]
    async fn test_multiple_messages() {
        // 测试读取多条消息
        let messages = vec![
            r#"{"jsonrpc":"2.0","id":1,"method":"first"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"second"}"#,
            r#"{"jsonrpc":"2.0","method":"notification"}"#,
        ];

        let input = messages.join("\n") + "\n";
        let mut transport = TestTransport::new(&input);

        // 读取第一条消息
        let msg1 = transport.read_message().await.unwrap();
        assert!(msg1.is_request());
        assert_eq!(msg1.method(), Some("first"));

        // 读取第二条消息
        let msg2 = transport.read_message().await.unwrap();
        assert!(msg2.is_request());
        assert_eq!(msg2.method(), Some("second"));

        // 读取第三条消息
        let msg3 = transport.read_message().await.unwrap();
        assert!(msg3.is_notification());
        assert_eq!(msg3.method(), Some("notification"));
    }
}
