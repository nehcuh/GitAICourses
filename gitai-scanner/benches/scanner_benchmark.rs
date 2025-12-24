use criterion::{BenchmarkId, Criterion, black_box, criterion_group, criterion_main};
use gitai_scanner::{PipelineConfig, RemoteScanMode, ScanInputs, scan_pipeline};
use std::io::Write as _;

/// 基准测试: 单文件扫描
fn bench_scan_single_file(c: &mut Criterion) {
    let code = r#"
    let password = "123";
    let api_key = "secret";
    // TODO: fix this later
    "#;

    let inputs = ScanInputs::Snippet { code: code.to_string(), path: "test.rs".to_string() };

    c.bench_function("scan_single_file", |b| {
        b.iter(|| {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(scan_pipeline(
                black_box(inputs.clone()),
                black_box(PipelineConfig::default()),
            ))
            .unwrap()
        })
    });
}

/// 基准测试: 多文件扫描 (不同规模)
fn bench_scan_multiple_files(c: &mut Criterion) {
    let mut group = c.benchmark_group("scan_multiple_files");

    for count in [10, 50, 100, 200].iter() {
        let files: Vec<(String, String)> = (0..*count)
            .map(|i| {
                (
                    format!("src/file_{}.rs", i),
                    r#"
                    let password = "123";
                    let api_key = "secret";
                    // TODO: fix this
                    "#
                    .to_string(),
                )
            })
            .collect();

        group.bench_with_input(BenchmarkId::from_parameter(count), count, |b, _| {
            b.iter(|| {
                let rt = tokio::runtime::Runtime::new().unwrap();
                let inputs = ScanInputs::Files(files.clone());
                rt.block_on(scan_pipeline(black_box(inputs), black_box(PipelineConfig::default())))
                    .unwrap()
            })
        });
    }

    group.finish();
}

/// 基准测试: 并行 vs 串行性能对比
fn bench_parallel_vs_sequential(c: &mut Criterion) {
    let file_count = 100;
    let files: Vec<(String, String)> = (0..file_count)
        .map(|i| {
            (
                format!("src/file_{}.rs", i),
                r#"
                let password = "123";
                let api_key = "secret";
                // TODO: fix this
                "#
                .to_string(),
            )
        })
        .collect();

    let mut group = c.benchmark_group("parallel_sequential");

    // 并行扫描 (当前实现)
    group.bench_function("parallel_rayon", |b| {
        b.iter(|| {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let inputs = ScanInputs::Files(files.clone());
            rt.block_on(scan_pipeline(black_box(inputs), black_box(PipelineConfig::default())))
                .unwrap()
        })
    });

    group.finish();
}

/// 基准测试: 不同语言文件扫描
fn bench_scan_different_languages(c: &mut Criterion) {
    let mut group = c.benchmark_group("different_languages");

    // Rust
    group.bench_function("rust", |b| {
        let code = r#"
        fn main() {
            let password = "admin";
            println!("{}", password);
        }
        "#;
        let inputs = ScanInputs::Snippet { code: code.to_string(), path: "main.rs".to_string() };

        b.iter(|| {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(scan_pipeline(
                black_box(inputs.clone()),
                black_box(PipelineConfig::default()),
            ))
            .unwrap()
        })
    });

    // Python
    group.bench_function("python", |b| {
        let code = r#"
        def main():
            password = "admin"
            print(password)

        if __name__ == "__main__":
            main()
        "#;
        let inputs = ScanInputs::Snippet { code: code.to_string(), path: "main.py".to_string() };

        b.iter(|| {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(scan_pipeline(
                black_box(inputs.clone()),
                black_box(PipelineConfig::default()),
            ))
            .unwrap()
        })
    });

    // JavaScript
    group.bench_function("javascript", |b| {
        let code = r#"
        function main() {
            const password = "admin";
            console.log(password);
        }

        main();
        "#;
        let inputs = ScanInputs::Snippet { code: code.to_string(), path: "main.js".to_string() };

        b.iter(|| {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(scan_pipeline(
                black_box(inputs.clone()),
                black_box(PipelineConfig::default()),
            ))
            .unwrap()
        })
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_scan_single_file,
    bench_scan_multiple_files,
    bench_parallel_vs_sequential,
    bench_scan_different_languages
);
criterion_main!(benches);
