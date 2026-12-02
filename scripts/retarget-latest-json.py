#!/usr/bin/env python3
"""把 latest.json 里各平台的下载地址前缀换成另一处。

GitHub Release 里的清单，url 指向 GitHub 自己的下载地址。直接原样搬到 ECS，
客户端拿到 ECS 的清单、却还去 GitHub 下安装包——GitHub 拉不动的时候，兜底那份
清单等于没用。所以发到 ECS 之前要把前缀换掉。

签名不动：minisign 签的是安装包内容，和 url 无关。

    python3 scripts/retarget-latest-json.py latest.json \
        --base https://ddns.cloud.imussa.cn/updates/
"""

import argparse
import json
import pathlib
import sys


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=pathlib.Path, help="要改写的 latest.json")
    parser.add_argument(
        "--base",
        required=True,
        help="新的下载前缀，例如 https://ddns.cloud.imussa.cn/updates/",
    )
    args = parser.parse_args()

    data = json.loads(args.path.read_text(encoding="utf-8"))
    base = args.base.rstrip("/") + "/"

    platforms = data.get("platforms") or {}
    if not platforms:
        print("清单里没有 platforms，什么都没改", file=sys.stderr)
        return 1

    for name, platform in platforms.items():
        url = platform.get("url")
        if not url:
            continue
        filename = url.rsplit("/", 1)[-1]
        platform["url"] = base + filename
        print(f"{name}: {platform['url']}")

    args.path.write_text(
        json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
