//! 每个种子独立生成一个用例，跳过之前的种子不会改变结果。
mod books;
use std::env;

fn parameter(name: &str, default: u32) -> u32 {
    match env::var(name) {
        Ok(value) => value
            .parse()
            .unwrap_or_else(|_| panic!("{name} 需要十进制非负整数")),
        Err(env::VarError::NotPresent) => default,
        Err(_) => panic!("{name} 需要有效的 Unicode 字符串"),
    }
}

pub fn cases() -> impl Iterator<Item = (u32, fastrand::Rng)> {
    let first = parameter("TXTREADER_FUZZ_SEED", 0);
    let count = parameter("TXTREADER_FUZZ_CASES", 64);
    assert!(count > 0, "TXTREADER_FUZZ_CASES 必须大于零");
    (0..count).map(move |i| {
        let seed = first.wrapping_add(i);
        (seed, fastrand::Rng::with_seed(u64::from(seed)))
    })
}
