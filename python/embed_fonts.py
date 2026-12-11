#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
生产级 OFD->PDF 离线公文字体子集回嵌工具。

功能：
1. 保留已完成字体嵌入（含 /FontFile /FontFile2 /FontFile3）的字体不动；
2. 对未嵌入的中文 /Type0（/UniGB-UCS2-H 或 /UniGB-UTF16-H）字体：
   - 扫描页面内容流（含多内容流数组与 /Form XObject）收集实际使用的 Unicode 字符；
   - 基于本机字库使用 fontTools.subset 裁剪真实字形子集（retain_gids=True）；
   - 按 Unicode 码点索引生成 /CIDToGIDMap 与 /ToUnicode CMap，改 /Encoding 为 /Identity-H；
   - Flate 压缩嵌入 /FontFile2，减小输出体积；
3. 对未嵌入的西文/数字 /TrueType 字体（如 WinAnsiEncoding）：
   - 裁剪常用 ASCII/Latin 子集，Flate 压缩嵌入 /FontFile2；
4. 原子落盘并输出结构化 JSON 诊断报告。
"""

from __future__ import annotations

import argparse
import io
import json
import logging
import os
import re
import sys
from collections import defaultdict
from pathlib import Path
from typing import Dict, Iterable, List, Optional, Set, Tuple

import pypdf
from fontTools import subset
from fontTools.ttLib import TTFont

logging.getLogger("fontTools").setLevel(logging.ERROR)
from pypdf.generic import (
    ArrayObject,
    DecodedStreamObject,
    DictionaryObject,
    NameObject,
    NumberObject,
)

FONT_SEARCH_DIRS = [
    os.path.expanduser("~/Library/Fonts"),
    os.path.expanduser(
        "~/Library/Containers/com.kingsoft.wpsoffice.mac/Data/Library/Fonts"
    ),
    "/Library/Fonts",
    "/System/Library/Fonts",
    "/System/Library/Fonts/Supplemental",
]

CORE_CHECK_FONTS = [
    "FZXBSK--GBK1-0",
    "FZXBSJW--GB1-0",
    "FZSSK--GBK1-0",
    "FangSong_GB2312",
    "KaiTi_GB2312",
    "SimHei",
    "SimSun",
    "MicrosoftYaHei",
]

# PostScript / PDF BaseFont -> 候选字体文件名列表（按优先级排列）
FONT_CANDIDATES: Dict[str, List[str]] = {
    # 方正小标宋
    "FZXBSK--GBK1-0": ["方正小标宋_GBK.TTF", "方正小标宋简体.ttf", "FZXBSK.TTF"],
    "FZXBSJW--GB1-0": ["方正小标宋简体.ttf", "方正小标宋_GBK.TTF", "FZXBSJW.TTF"],
    "FZXBS": ["方正小标宋_GBK.TTF", "方正小标宋简体.ttf"],
    # 方正大标宋
    "FZDBSK--GBK1-0": ["方正大标宋_GBK.ttf", "方正大标宋简体.ttf"],
    "FZDBSJW--GB1-0": ["方正大标宋_GBK.ttf"],
    # 方正书宋 / 宋体
    "FZSSK--GBK1-0": ["方正书宋_GBK.TTF", "宋体_常规.ttc"],
    "FZSSJW--GB1-0": ["方正书宋_GBK.TTF", "宋体_常规.ttc"],
    "SimSun": ["宋体_常规.ttc", "SimSun.ttf", "Songti.ttc"],
    "NSimSun": ["宋体_常规.ttc", "SimSun.ttf", "Songti.ttc"],
    "STSong": ["宋体_常规.ttc", "Songti.ttc", "方正书宋_GBK.TTF"],
    # 方正仿宋 / 仿宋
    "FangSong_GB2312": ["仿宋_常规.ttf", "MacFSGB2312.ttf", "方正仿宋_GBK.TTF", "方正仿宋简体.ttf"],
    "FangSong": ["仿宋_常规.ttf", "MacFSGB2312.ttf", "方正仿宋_GBK.TTF"],
    "FZFSK--GBK1-0": ["方正仿宋_GBK.TTF", "仿宋_常规.ttf", "MacFSGB2312.ttf"],
    "FZFSJW--GB1-0": ["方正仿宋简体.ttf", "方正仿宋_GBK.TTF", "仿宋_常规.ttf"],
    "STFangsong": ["仿宋_常规.ttf", "STFangsong.ttf", "MacFSGB2312.ttf"],
    # 方正楷体 / 楷体
    "KaiTi_GB2312": ["Kaiti_GB2312.ttf", "楷体_常规.ttf", "方正楷体_GBK.TTF", "方正楷体简体.TTF"],
    "KaiTi": ["楷体_常规.ttf", "Kaiti_GB2312.ttf", "方正楷体_GBK.TTF"],
    "FZKTK--GBK1-0": ["方正楷体_GBK.TTF", "楷体_常规.ttf", "Kaiti_GB2312.ttf"],
    "FZKTJW--GB1-0": ["方正楷体简体.TTF", "方正楷体_GBK.TTF", "Kaiti_GB2312.ttf"],
    "STKaiti": ["楷体_常规.ttf", "Kaiti_GB2312.ttf"],
    # 方正黑体 / 黑体
    "SimHei": ["黑体_常规.ttf", "方正黑体_GBK.TTF", "方正黑体简体.TTF"],
    "FZHTK--GBK1-0": ["方正黑体_GBK.TTF", "黑体_常规.ttf"],
    "FZHTJW--GB1-0": ["方正黑体简体.TTF", "方正黑体_GBK.TTF", "黑体_常规.ttf"],
    "STHeiti": ["黑体_常规.ttf", "STHeiti Light.ttc"],
    # 微软雅黑
    "MicrosoftYaHei": ["msyh.ttc", "思源黑体 CN Regular.otf", "黑体_常规.ttf"],
    "MicrosoftYaHei-Bold": ["msyhbd.ttc", "思源黑体 CN Bold.otf", "黑体_常规.ttf"],
    "MicrosoftYaHeiLight": ["msyhl.ttc", "msyh.ttc"],
    # 思源系列
    "SourceHanSansCN-Regular": ["思源黑体 CN Regular.otf", "msyh.ttc"],
    "SourceHanSansCN-Bold": ["思源黑体 CN Bold.otf", "msyhbd.ttc"],
    "SourceHanSansCN-Medium": ["思源黑体 CN Medium.ttf", "msyh.ttc"],
}

TOKEN_RE = re.compile(
    rb"/([A-Za-z0-9#\.\-\+_]+)\s+[-\d\.]+\s+Tf|\((?:\\.|[^\\()])*\)|<[0-9A-Fa-f\s]*>|TJ|Tj"
)


def strip_subset_prefix(basefont: str) -> str:
    name = basefont.lstrip("/")
    if len(name) > 7 and name[6] == "+" and name[:6].isalpha() and name[:6].isupper():
        return name[7:]
    return name


def get_effective_search_dirs(
    extra_dirs: Optional[Iterable[str]] = None,
    base_dirs: Iterable[str] = FONT_SEARCH_DIRS,
) -> List[str]:
    dirs: List[str] = []
    if extra_dirs:
        dirs.extend(os.path.expanduser(d) for d in extra_dirs if d)
    env_dirs = os.environ.get("OFD2PDF_FONT_DIRS", "")
    if env_dirs:
        dirs.extend(os.path.expanduser(d) for d in env_dirs.split(os.pathsep) if d)
    dirs.extend(os.path.expanduser(d) for d in base_dirs if d)
    return dirs


def build_font_index(
    search_dirs: Optional[Iterable[str]] = None,
    extra_dirs: Optional[Iterable[str]] = None,
) -> Dict[str, str]:
    """扫描系统与容器字体目录，建立小写文件名 -> 绝对路径索引（先出现优先）。"""
    effective_dirs = (
        [os.path.expanduser(d) for d in (extra_dirs or []) if d]
        + [os.path.expanduser(d) for d in search_dirs if d]
        if search_dirs is not None
        else get_effective_search_dirs(extra_dirs=extra_dirs)
    )
    index: Dict[str, str] = {}
    for d in effective_dirs:
        if not os.path.isdir(d):
            continue
        try:
            entries = sorted(os.listdir(d))
        except OSError:
            continue
        for fn in entries:
            if not fn.lower().endswith((".ttf", ".otf", ".ttc")):
                continue
            key = fn.lower()
            if key not in index:
                index[key] = os.path.join(d, fn)
    return index


def resolve_font_path(basefont: str, font_index: Dict[str, str]) -> Optional[str]:
    clean = strip_subset_prefix(basefont)
    # 1. 精确映射表
    for cand_key in (clean, clean.split(",")[0].strip()):
        cands = FONT_CANDIDATES.get(cand_key)
        if cands:
            for c in cands:
                hit = font_index.get(c.lower())
                if hit:
                    return hit
    # 2. 按文件名直接匹配（如去除空格、下划线）
    norm_target = re.sub(r"[\s_\-]+", "", clean).lower()
    for fn_lower, full_path in font_index.items():
        stem_norm = re.sub(r"[\s_\-]+", "", os.path.splitext(fn_lower)[0])
        if stem_norm == norm_target:
            return full_path
    return None


def parse_pdf_string(token: bytes) -> bytes:
    if token.startswith(b"("):
        inner = token[1:-1]
        out = bytearray()
        i = 0
        esc_map = {0x6E: 10, 0x72: 13, 0x74: 9, 0x62: 8, 0x66: 12}
        n = len(inner)
        while i < n:
            c = inner[i]
            if c == 0x5C:
                i += 1
                if i >= n:
                    break
                d = inner[i]
                if d in esc_map:
                    out.append(esc_map[d])
                elif 0x30 <= d <= 0x37:
                    j = i
                    val = 0
                    while j < n and j < i + 3 and 0x30 <= inner[j] <= 0x37:
                        val = val * 8 + (inner[j] - 0x30)
                        j += 1
                    out.append(val & 0xFF)
                    i = j - 1
                else:
                    out.append(d)
            else:
                out.append(c)
            i += 1
        return bytes(out)

    hx = re.sub(rb"\s", b"", token[1:-1])
    if len(hx) % 2:
        hx += b"0"
    try:
        return bytes.fromhex(hx.decode("ascii"))
    except ValueError:
        return b""


def iter_content_streams(container_obj) -> List[bytes]:
    """提取页面或 Form XObject 的全部原始字节流。"""
    streams: List[bytes] = []
    contents = container_obj.get("/Contents")
    if contents is not None:
        obj = contents.get_object()
        if isinstance(obj, ArrayObject):
            for item in obj:
                try:
                    streams.append(item.get_object().get_data())
                except Exception:
                    pass
        else:
            try:
                streams.append(obj.get_data())
            except Exception:
                pass
    elif hasattr(container_obj, "get_data"):
        try:
            streams.append(container_obj.get_data())
        except Exception:
            pass
    return streams


def collect_used_cids_from_container(
    container_obj,
    used_by_base: Dict[str, Set[int]],
    visited_xobjects: Set[int],
) -> None:
    res = container_obj.get("/Resources")
    if res is not None:
        res = res.get_object()
    else:
        res = {}

    font_map: Dict[str, str] = {}
    fonts_dict = res.get("/Font") if isinstance(res, DictionaryObject) else None
    if fonts_dict is not None:
        fonts_dict = fonts_dict.get_object()
        for k, v in fonts_dict.items():
            fo = v.get_object()
            if str(fo.get("/Subtype")) == "/Type0":
                enc = str(fo.get("/Encoding", ""))
                if enc in ("/UniGB-UCS2-H", "/UniGB-UTF16-H"):
                    base = strip_subset_prefix(str(fo.get("/BaseFont", "")))
                    font_map[str(k)] = base

    if font_map:
        for raw_bytes in iter_content_streams(container_obj):
            cur_base: Optional[str] = None
            for m in TOKEN_RE.finditer(raw_bytes):
                tok = m.group(0)
                if tok.endswith(b"Tf"):
                    fname = "/" + m.group(1).decode("latin-1")
                    cur_base = font_map.get(fname)
                elif tok in (b"Tj", b"TJ"):
                    continue
                elif cur_base:
                    b = parse_pdf_string(tok)
                    # 按 2 字节大端 UCS-2/UTF-16 读取码点
                    for i in range(0, len(b) - 1, 2):
                        cid = (b[i] << 8) | b[i + 1]
                        if cid:
                            used_by_base[cur_base].add(cid)

    # 递归扫描 Form XObject
    xobjects = res.get("/XObject") if isinstance(res, DictionaryObject) else None
    if xobjects is not None:
        xobjects = xobjects.get_object()
        for _, xv in xobjects.items():
            xo = xv.get_object()
            if id(xo) in visited_xobjects:
                continue
            if str(xo.get("/Subtype")) == "/Form":
                visited_xobjects.add(id(xo))
                collect_used_cids_from_container(xo, used_by_base, visited_xobjects)


def font_is_embedded(font_obj: DictionaryObject) -> bool:
    subtype = str(font_obj.get("/Subtype", ""))
    if subtype == "/Type0":
        desc = font_obj.get("/DescendantFonts")
        if not desc:
            return False
        df = desc[0].get_object()
        fd = df.get("/FontDescriptor")
        if not fd:
            return False
        fdo = fd.get_object()
        return any(k in fdo for k in ("/FontFile", "/FontFile2", "/FontFile3"))
    fd = font_obj.get("/FontDescriptor")
    if not fd:
        return False
    fdo = fd.get_object()
    return any(k in fdo for k in ("/FontFile", "/FontFile2", "/FontFile3"))


def make_flate_stream(raw_bytes: bytes, length1: Optional[int] = None) -> pypdf.generic.EncodedStreamObject:
    s = DecodedStreamObject()
    s.set_data(raw_bytes)
    enc = s.flate_encode()
    if length1 is not None:
        enc[NameObject("/Length1")] = NumberObject(length1)
    return enc


def subset_type0_font(font_path: str, cids: Set[int]) -> Tuple[bytes, Dict[int, int], List[int]]:
    tt = TTFont(font_path, fontNumber=0)
    cmap = None
    for t in tt["cmap"].tables:
        if t.platformID == 3 and t.platEncID in (1, 10):
            cmap = t.cmap
            break
    if cmap is None:
        cmap = tt.getBestCmap() or {}

    uni = {c for c in cids if c in cmap}
    missing = sorted(cids - uni)
    if not uni:
        return b"", {}, missing

    opts = subset.Options()
    opts.retain_gids = True
    opts.drop_tables += ["DSIG"]
    opts.name_IDs = ["*"]
    opts.notdef_outline = True
    sub = subset.Subsetter(options=opts)
    sub.populate(unicodes=uni)
    sub.subset(tt)

    gid_map = {c: tt.getGlyphID(cmap[c]) for c in uni}
    buf = io.BytesIO()
    tt.save(buf)
    return buf.getvalue(), gid_map, missing


def subset_truetype_latin(font_path: str) -> bytes:
    tt = TTFont(font_path, fontNumber=0)
    for tbl in ("GSUB", "GPOS", "GDEF"):
        if tbl in tt:
            del tt[tbl]
    opts = subset.Options()
    opts.retain_gids = False
    opts.drop_tables += ["DSIG"]
    sub = subset.Subsetter(options=opts)
    sub.populate(unicodes=set(range(0x20, 0x100)))
    sub.subset(tt)
    buf = io.BytesIO()
    tt.save(buf)
    return buf.getvalue()


def build_tounicode_cmap(cids: Iterable[int]) -> bytes:
    lines = [
        "/CIDInit /ProcSet findresource begin",
        "12 dict begin",
        "begincmap",
        "/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def",
        "/CMapName /Adobe-Identity-UCS def",
        "/CMapType 2 def",
        "1 begincodespacerange",
        "<0000> <FFFF>",
        "endcodespacerange",
    ]
    items = sorted(set(cids))
    for i in range(0, len(items), 100):
        chunk = items[i : i + 100]
        lines.append(f"{len(chunk)} beginbfchar")
        for c in chunk:
            lines.append(f"<{c:04X}> <{c:04X}>")
        lines.append("endbfchar")
    lines.extend(["endcmap", "CMapName currentdict /CMap defineresource pop", "end", "end"])
    return "\n".join(lines).encode("ascii")


def check_fonts(
    extra_font_dirs: Optional[Iterable[str]] = None,
    search_dirs: Optional[Iterable[str]] = None,
) -> dict:
    effective_dirs = (
        [os.path.expanduser(d) for d in (extra_font_dirs or []) if d]
        + [os.path.expanduser(d) for d in search_dirs if d]
        if search_dirs is not None
        else get_effective_search_dirs(extra_dirs=extra_font_dirs)
    )
    idx = build_font_index(search_dirs=effective_dirs)
    fonts = {name: resolve_font_path(name, idx) for name in CORE_CHECK_FONTS}
    return {
        "search_dirs": effective_dirs,
        "indexed_count": len(idx),
        "fonts": fonts,
    }


def process_pdf(
    src_path: str,
    dst_path: str,
    extra_font_dirs: Optional[Iterable[str]] = None,
) -> dict:
    font_index = build_font_index(extra_dirs=extra_font_dirs)
    reader = pypdf.PdfReader(src_path)

    used_type0: Dict[str, Set[int]] = defaultdict(set)
    visited_xobjects: Set[int] = set()
    for page in reader.pages:
        collect_used_cids_from_container(page, used_type0, visited_xobjects)

    writer = pypdf.PdfWriter(clone_from=reader)

    type0_cache: Dict[str, Tuple[bytes, Dict[int, int]]] = {}
    tt_cache: Dict[str, bytes] = {}

    embedded_list: List[str] = []
    skipped_embedded: List[str] = []
    unmapped: Set[str] = set()
    unhandled: Set[str] = set()
    missing_glyphs: Dict[str, List[str]] = {}
    modified = False
    processed_fonts: Set[int] = set()

    def inspect_font_dict(fonts_dict) -> None:
        nonlocal modified
        if fonts_dict is None:
            return
        fonts_obj = fonts_dict.get_object()
        for _, fv in fonts_obj.items():
            fo = fv.get_object()
            if id(fo) in processed_fonts:
                continue
            processed_fonts.add(id(fo))
            base_raw = str(fo.get("/BaseFont", ""))
            base = strip_subset_prefix(base_raw)
            subtype = str(fo.get("/Subtype", ""))

            if font_is_embedded(fo):
                if base not in skipped_embedded:
                    skipped_embedded.append(base)
                continue

            if subtype == "/Type0":
                enc = str(fo.get("/Encoding", ""))
                if enc not in ("/UniGB-UCS2-H", "/UniGB-UTF16-H"):
                    unhandled.add(f"{base} (Type0 encoding={enc})")
                    continue
                if base not in type0_cache:
                    fpath = resolve_font_path(base, font_index)
                    if not fpath:
                        unmapped.add(base)
                        continue
                    cids = used_type0.get(base, set())
                    if not cids:
                        continue
                    raw_ttf, gid_map, miss = subset_type0_font(fpath, cids)
                    if miss:
                        missing_glyphs[base] = [f"0x{x:04X}" for x in miss[:10]]
                    if not raw_ttf:
                        unhandled.add(f"{base} (empty subset)")
                        continue
                    type0_cache[base] = (raw_ttf, gid_map)

                raw_ttf, gid_map = type0_cache[base]
                desc = fo.get("/DescendantFonts")
                if not desc:
                    unhandled.add(f"{base} (no DescendantFonts)")
                    continue
                df = desc[0].get_object()
                fd_ref = df.get("/FontDescriptor")
                if not fd_ref:
                    unhandled.add(f"{base} (no FontDescriptor)")
                    continue
                fd = fd_ref.get_object()

                fs_obj = make_flate_stream(raw_ttf, length1=len(raw_ttf))
                fd[NameObject("/FontFile2")] = writer._add_object(fs_obj)

                maxc = max(gid_map) if gid_map else 0
                arr = bytearray(2 * (maxc + 1))
                for c, g in gid_map.items():
                    arr[2 * c] = (g >> 8) & 0xFF
                    arr[2 * c + 1] = g & 0xFF
                cid_stream = make_flate_stream(bytes(arr))
                df[NameObject("/CIDToGIDMap")] = writer._add_object(cid_stream)
                df[NameObject("/DW")] = NumberObject(1000)
                fo[NameObject("/Encoding")] = NameObject("/Identity-H")

                tu_bytes = build_tounicode_cmap(gid_map.keys())
                fo[NameObject("/ToUnicode")] = writer._add_object(make_flate_stream(tu_bytes))
                if f"{base}(Type0)" not in embedded_list:
                    embedded_list.append(f"{base}(Type0)")
                modified = True

            elif subtype == "/TrueType":
                fd_ref = fo.get("/FontDescriptor")
                if not fd_ref:
                    continue
                fpath = resolve_font_path(base, font_index)
                if not fpath:
                    unmapped.add(base)
                    continue
                if base not in tt_cache:
                    tt_cache[base] = subset_truetype_latin(fpath)
                raw_ttf = tt_cache[base]
                fd = fd_ref.get_object()
                fd[NameObject("/FontFile2")] = writer._add_object(
                    make_flate_stream(raw_ttf, length1=len(raw_ttf))
                )
                if f"{base}(TrueType)" not in embedded_list:
                    embedded_list.append(f"{base}(TrueType)")
                modified = True

    seen_containers: Set[int] = set()

    def walk_resources(container_obj) -> None:
        if id(container_obj) in seen_containers:
            return
        seen_containers.add(id(container_obj))
        res = container_obj.get("/Resources")
        if res is None:
            return
        res_obj = res.get_object()
        inspect_font_dict(res_obj.get("/Font"))
        xobjects = res_obj.get("/XObject")
        if xobjects is not None:
            for _, xv in xobjects.get_object().items():
                xo = xv.get_object()
                if str(xo.get("/Subtype")) == "/Form":
                    walk_resources(xo)

    for page in writer.pages:
        walk_resources(page)

    dst_abs = os.path.abspath(dst_path)
    tmp_dst = f"{dst_abs}.tmp.{os.getpid()}"
    if modified or os.path.abspath(src_path) != dst_abs:
        with open(tmp_dst, "wb") as f:
            writer.write(f)
        os.replace(tmp_dst, dst_abs)

    return {
        "status": "ok",
        "input": src_path,
        "output": dst_path,
        "modified": modified,
        "embedded": embedded_list,
        "skipped_already_embedded": skipped_embedded,
        "unmapped": sorted(unmapped),
        "unhandled": sorted(unhandled),
        "missing_glyphs": missing_glyphs,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="OFD->PDF 离线公文字体子集回嵌")
    parser.add_argument("input", nargs="?", help="输入 PDF 路径")
    parser.add_argument("-o", "--output", help="输出 PDF 路径（默认原地原子更新）")
    parser.add_argument(
        "--font-dir",
        action="append",
        default=[],
        help="额外扫描的字体目录（可重复指定，优先级高于系统目录）",
    )
    parser.add_argument(
        "--check-fonts",
        action="store_true",
        help="仅检查核心公文字体解析状态并输出 JSON",
    )
    args = parser.parse_args()

    if args.check_fonts:
        print(json.dumps(check_fonts(extra_font_dirs=args.font_dir), ensure_ascii=False))
        return

    if not args.input:
        parser.error("the following arguments are required: input")

    dst = args.output or args.input
    res = process_pdf(args.input, dst, extra_font_dirs=args.font_dir)
    print(json.dumps(res, ensure_ascii=False))


if __name__ == "__main__":
    main()
