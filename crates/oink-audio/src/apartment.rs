use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
pub struct WorkerApartment(std::marker::PhantomData<*mut ()>);
impl WorkerApartment {
    pub fn new() -> Result<Self, String> {
        // SAFETY: constructed/dropped on the audio worker, after COM objects.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|e| e.to_string())?;
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for WorkerApartment {
    fn drop(&mut self) {
        // SAFETY: balances this thread's successful initialization, after interfaces drop.
        unsafe {
            CoUninitialize();
        }
    }
}
