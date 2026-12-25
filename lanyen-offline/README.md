# lanyen.de 工具箱離線版（Rust）

Windows 10／11 x64 可攜式程式。行為對照目前的 `lanyen/menu.ps1` 與 FLGPQT 腳本。

建置：

```
cargo test
cargo build --release --target x86_64-pc-windows-msvc
```

產出：`target/x86_64-pc-windows-msvc/release/lanyen-offline.exe`

大型驅動與工具不進 Git。用程式選單 [7] 下載到 `data`。
