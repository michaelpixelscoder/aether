//! CPU wall time for named scopes. One active game per process. Scopes may run
//! on worker threads, so collect before publishing at the end of each frame.
use bevy::platform::time::Instant;
use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
pub type Samples = BTreeMap<&'static str, f64>;
static ENABLED: AtomicBool = AtomicBool::new(false);
static TIMINGS: Mutex<Samples> = Mutex::new(BTreeMap::new());
pub struct Scope(&'static str, Instant);
pub fn scope(name: &'static str) -> Option<Scope> {
    ENABLED
        .load(Ordering::Relaxed)
        .then(|| Scope(name, Instant::now()))
}
impl Drop for Scope {
    fn drop(&mut self) {
        let ms = self.1.elapsed().as_secs_f64() * 1000.;
        *TIMINGS.lock().unwrap().entry(self.0).or_default() += ms;
    }
}
pub fn capture(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    take();
}
pub fn take() -> Samples {
    std::mem::take(&mut *TIMINGS.lock().unwrap())
}
