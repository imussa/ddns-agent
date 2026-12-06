//! 配置文件的原子写入。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// 写文件串行化：后台任务和界面命令都会保存配置，同时写同一个临时文件会互相踩。
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// 原子替换写入。
///
/// 先整份写进同目录的 `<name>.tmp` 并 sync，再 rename 覆盖正式文件。同目录
/// rename 是原子的：读到的要么是完整的旧内容，要么是完整的新内容，不会是
/// 「写到一半」的空文件。写入前把上一份留成 `<name>.bak`，手工改坏或别处
/// 写入中断时还能捞回来。
pub fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let tmp = sibling(path, "tmp");
    let bak = sibling(path, "bak");

    let _guard = WRITE_LOCK.lock().unwrap_or_else(|err| err.into_inner());

    // 这一步失败时正式文件还是上一份好的
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }

    if path.exists() {
        let _ = fs::copy(path, &bak);
    }

    rename_with_retry(&tmp, path)
}

/// `config.json` + `bak` → `config.json.bak`
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "config".to_string());
    path.with_file_name(format!("{name}.{suffix}"))
}

fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = std::io::Error::other("重命名未执行");
    for attempt in 0..5u64 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) => {
                last = err;
                // Windows 上杀毒和索引服务会短暂占用刚写好的文件
                std::thread::sleep(Duration::from_millis(20 * (attempt + 1)));
            }
        }
    }
    let _ = fs::remove_file(from);
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("ddns-atomic-{tag}-{nanos}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn 写入后不留临时文件且上一份进了备份() {
        let dir = temp_dir("basic");
        let target = dir.join("config.json");

        write(&target, "first").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "first");
        assert!(!dir.join("config.json.tmp").exists());
        // 第一次写没有旧文件可备份
        assert!(!dir.join("config.json.bak").exists());

        write(&target, "second").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "second");
        assert_eq!(
            fs::read_to_string(dir.join("config.json.bak")).unwrap(),
            "first"
        );

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn 目标目录不存在时会自动创建() {
        let dir = temp_dir("nested").join("a").join("b");
        let target = dir.join("frp.json");

        write(&target, "{}").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "{}");

        fs::remove_dir_all(&dir).unwrap();
    }
}
