# Hướng dẫn Release hàng ngày

Operon phát hành **2 stream độc lập**, mỗi stream tự host release trong repo của mình:

| Bạn vừa sửa gì? | Repo | Tag | Release công bố tại | Đầu ra cho người dùng |
| :--- | :--- | :--- | :--- | :--- |
| **Rust / CLI / Gateway** (`crates/`, `opn.exe`) | `operon-system/operon` | `cli-vX.Y.Z` | `operon/releases` | `operon-windows-x64.exe`, `install.ps1`, `install.sh`, `SHA256SUMS.txt` |
| **Web / Desktop Console / Quiz** (`console/`) | `operon-system/console` | `console-vX.Y.Z` | `console/releases` + nhánh `release-state` | `Operon-*-setup.exe`, `portable.zip`, `web.zip`, `release-manifest.json` |

Version bắt đầu lại từ `0.1.0` cho cả hai stream; chỉ cắt `1.0.0` khi ra mắt chính thức.

---

## Bước 1: Kiểm tra & đẩy code lên `main`

```bash
node scripts/local-ci.mjs all
```

Sau đó đẩy `console/` trước rồi mới đẩy `operon/` (operon ghim gitlink `console`):

```bash
# Nếu có sửa trong console/
git -C console push origin main

# Đẩy repo gốc operon
git push origin main
```

---

## Bước 2: Đánh tag phát hành (`tag ++` tự động)

Không cần sửa file version bằng tay — GitHub Actions tự lấy version từ tên tag. Script tự tăng tag (`patch`, hoặc thêm `--minor` / `--major`) và push lên đúng repo:

```bash
# 1. Xem trước tag kế tiếp (an toàn, chưa push)
node scripts/releases.mjs --next all

# 2. Tự đẩy main + tạo tag ++ và push lên GitHub (chọn cli | console | all)
node scripts/releases.mjs --next cli --push        # -> tag cli-vX.Y.Z trong operon
node scripts/releases.mjs --next console --push    # -> tag console-vX.Y.Z trong console
node scripts/releases.mjs --next all --push
```

*(Nếu muốn tự gõ tay: `git tag cli-vX.Y.Z && git push origin cli-vX.Y.Z` cho CLI, hoặc `git -C console tag console-vX.Y.Z && git -C console push origin console-vX.Y.Z` cho Console. Nhớ sync `crates/cli/openapi.json` ở Bước 1 nếu có sửa API Gateway.)*

Hai stream không phụ thuộc nhau: tag `console-v*` **không** cần operon đã bump submodule, và release console không cần token ghi chéo repo.

---

## Bước 3: Kiểm tra kết quả

```bash
node scripts/releases.mjs --commands
```

Phía người dùng cuối:
- **Cài mới CLI:** `irm https://github.com/operon-system/operon/releases/latest/download/install.ps1 | iex`
- **Cập nhật Desktop:** Tauri updater đọc `https://raw.githubusercontent.com/operon-system/console/release-state/updates/{stable,beta,nightly}/latest.json`
- **Console releases:** https://github.com/operon-system/console/releases

> **Nếu bản vừa phát hành gặp lỗi:** không sửa đè tag cũ — chỉ cần sửa bug trên `main` rồi phát hành bản patch cao hơn (`X.Y.Z+1`).
> Tag là bất biến: luôn đặt trên commit `main`, không xoá/di chuyển tag đã tạo. Chỉ release CLI dùng `--latest` (để `/releases/latest` của operon luôn là installer CLI).

---

## Tra cứu nhanh

```bash
# Thử nghiệm cập nhật Desktop tại máy không cần push GitHub
pnpm --dir console updater:simulate --server-only --apply-config
```

| Thành phần | Vị trí |
| :--- | :--- |
| Workflow build CLI (`cli-v*`) | [`operon/.github/workflows/release.yml`](../.github/workflows/release.yml) |
| CI CLI | [`operon/.github/workflows/ci.yml`](../.github/workflows/ci.yml) |
| Workflow release Console (`console-v*`) | [`console/.github/workflows/release.yml`](../../console/.github/workflows/release.yml) |
| CI Console | [`console/.github/workflows/ci-console.yml`](../../console/.github/workflows/ci-console.yml) |
| Deploy Web / Quiz / Quiz Packs | `console/.github/workflows/deploy-web.yml`, `deploy-quiz.yml`, `deploy-quiz-packs.yml` |
| Release registry + feed Desktop | `console` repo, nhánh `release-state` (`registry.json`, `updates/<channel>/latest.json`) |
