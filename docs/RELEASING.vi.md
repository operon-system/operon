# Hướng dẫn Release hàng ngày

Operon phát hành **1 kênh chính thức (`stable`)** cho 2 thành phần riêng:

| Bạn vừa sửa gì? | Phát hành bằng tag nào? | Đầu ra cho người dùng |
| :--- | :--- | :--- |
| **Rust / CLI / Gateway** (`crates/`, `opn.exe`) | `core-vX.Y.Z` | `opn.exe`, `install.ps1`, `install.sh` |
| **Giao diện Web / Desktop App** (`console/`) | `console-vX.Y.Z` | `opn web` (`web.zip`), `opn desk` (`Setup.exe`, `portable.zip`) |

---

## Bước 1: Kiểm tra & đẩy code lên `main`

```bash
node scripts/local-ci.mjs all
```

Sau đó đẩy code qua proxy (`tunnel status` đang `ONLINE`), luôn đẩy `console/` trước rồi mới đẩy `operon/`:

```bash
# Nếu có sửa trong console/
git -C console spush origin main

# Đẩy repo gốc operon
git spush origin main
```

---

## Bước 2: Tăng version & gắn tag phát hành

### A. Phát hành CLI (`core-vX.Y.Z`)
1. Tăng `version` trong [`crates/cli/Cargo.toml`](../crates/cli/Cargo.toml) *(nếu đổi API Gateway nhớ chạy `OPERON_UPDATE_OPENAPI=1 cargo test -p operon --lib test_openapi_spec_generation`)* rồi commit + `git spush origin main`.
2. Gắn tag:
   ```bash
   git tag core-vX.Y.Z origin/main
   git spush origin core-vX.Y.Z
   ```

### B. Phát hành Web & Desktop (`console-vX.Y.Z`)
1. Tăng version trong `console/`, chạy `pnpm --dir console release:check`, rồi commit + `git spush` cả `console/` và `operon/` lên `main`:
   ```bash
   pnpm --dir console release:version X.Y.Z
   ```
2. Gắn tag trên repo gốc `operon/`:
   ```bash
   git fetch origin main
   git tag console-vX.Y.Z origin/main
   git spush origin console-vX.Y.Z
   ```
3. Vào **GitHub Actions** -> bấm **Approve** ở bước `Publish immutable release` (`release-stable`).

---

## Bước 3: Kiểm tra kết quả

```bash
node scripts/releases.mjs --commands
```

Phía người dùng cuối:
- **Cài mới CLI:** `irm https://github.com/operon-system/operon/releases/latest/download/install.ps1 | iex`
- **Mở giao diện / cập nhật:** `opn web`, `opn desk`, hoặc `opn update --all`

> **Nếu bản vừa phát hành gặp lỗi:** không sửa đè tag cũ — chỉ cần sửa bug trên `main` rồi phát hành bản patch cao hơn (`X.Y.Z+1`).

---

## Tra cứu nhanh (khi cần thử local hoặc sửa CI)

```bash
# Thử nghiệm cập nhật Desktop tại máy không cần push GitHub
pnpm --dir console updater:simulate --server-only --apply-config
```

| Thành phần | Vị trí |
| :--- | :--- |
| Workflow build CLI (`core-v*`) | [`.github/workflows/release.yml`](../.github/workflows/release.yml) |
| Workflow build Console (`console-v*`) | [`.github/workflows/console-release.yml`](../.github/workflows/console-release.yml) |
| Deploy Web Pages (khi push `main`) | [`.github/workflows/console-deploy-pages.yml`](../.github/workflows/console-deploy-pages.yml) |
| Feed cập nhật Desktop (`tauri.conf.json`) | Nhánh `release-state/updates/stable/latest.json` (tự cập nhật khi publish `console-v*`) |
