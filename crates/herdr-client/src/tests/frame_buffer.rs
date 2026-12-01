use super::*;
use crate::frame::BUFFER_SHRINK_THRESHOLD;

struct SplitTimeoutReader {
    chunks: std::collections::VecDeque<io::Result<Vec<u8>>>,
}

impl Read for SplitTimeoutReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(front) = self.chunks.front_mut() else {
            return Ok(0);
        };
        match front {
            Ok(bytes) => {
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                bytes.drain(..n);
                if bytes.is_empty() {
                    self.chunks.pop_front();
                }
                Ok(n)
            }
            Err(_) => Err(self.chunks.pop_front().unwrap().unwrap_err()),
        }
    }
}

#[test]
fn oversized_frame_buffer_shrinks_after_complete_frame() {
    let mut reader = FrameReader::new();
    let large = ServerMessage::Clipboard {
        data: "A".repeat(BUFFER_SHRINK_THRESHOLD + 64 * 1024),
    };
    let large_wire = encode_message(&large, MAX_GRAPHICS_FRAME_SIZE).unwrap();
    let mut cursor = io::Cursor::new(large_wire);
    let mut decoded = None;
    while decoded.is_none() {
        decoded = reader.poll(&mut cursor).unwrap();
    }
    assert!(matches!(decoded, Some(ServerMessage::Clipboard { .. })));
    assert!(reader.bytes.capacity() <= BUFFER_SHRINK_THRESHOLD);

    let small = ServerMessage::TerminalBell { count: 1 };
    let small_wire = encode_message(&small, MAX_FRAME_SIZE).unwrap();
    let mut cursor = io::Cursor::new(small_wire);
    let mut decoded = None;
    while decoded.is_none() {
        decoded = reader.poll(&mut cursor).unwrap();
    }
    assert!(matches!(
        decoded,
        Some(ServerMessage::TerminalBell { count: 1 })
    ));
    assert!(reader.bytes.capacity() <= BUFFER_SHRINK_THRESHOLD);
}

#[test]
fn partial_frame_survives_read_timeout_and_shrinks_after_completion() {
    let mut reader = FrameReader::new();
    let large = ServerMessage::Clipboard {
        data: "B".repeat(BUFFER_SHRINK_THRESHOLD + 32 * 1024),
    };
    let wire = encode_message(&large, MAX_GRAPHICS_FRAME_SIZE).unwrap();
    let split = wire.len() / 2;
    let mut stream = SplitTimeoutReader {
        chunks: [
            Ok(wire[..split].to_vec()),
            Err(io::Error::from(io::ErrorKind::TimedOut)),
            Ok(wire[split..].to_vec()),
        ]
        .into_iter()
        .collect(),
    };
    let mut decoded = None;
    while decoded.is_none() {
        decoded = reader.poll(&mut stream).unwrap();
    }
    assert!(matches!(decoded, Some(ServerMessage::Clipboard { .. })));
    assert!(reader.bytes.capacity() <= BUFFER_SHRINK_THRESHOLD);
}
