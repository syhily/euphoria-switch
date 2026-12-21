fn main() {
    let now = yu_engine::host_clock::local_now();
    println!("local_now from main: {:?}", now.map(|t| (t.year, t.month, t.day, t.hour, t.minute, t.second)));
    let h = std::thread::spawn(|| {
        yu_engine::host_clock::local_now().map(|t| (t.year, t.month, t.day, t.hour, t.minute, t.second))
    });
    println!("local_now from worker thread: {:?}", h.join());
}
