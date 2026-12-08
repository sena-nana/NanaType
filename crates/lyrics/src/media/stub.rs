use super::{MediaBackend, RawSession};

#[derive(Default)]
pub struct StubMediaBackend;

impl MediaBackend for StubMediaBackend {
    fn poll(&mut self, _now_wall_ms: u64) -> Result<Vec<RawSession>, String> {
        Ok(Vec::new())
    }
}
