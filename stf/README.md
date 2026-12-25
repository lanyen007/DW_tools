# StF（Scan to Folder）

Windows 10／11 x64 可攜式程式。接收影印機掃描檔，並在視窗中查看與整理。

建置：

```
cargo test --locked
cargo build --release --locked --target x86_64-pc-windows-msvc
```

產出：`target/x86_64-pc-windows-msvc/release/StF.exe`

使用方式見 `使用說明.txt`。
