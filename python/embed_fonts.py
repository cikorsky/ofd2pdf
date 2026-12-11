#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
OFD->PDF 离线公文字体子集回嵌工具。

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
    "FZXiaoBiaoSong-B05S": ["方正小标宋简体.ttf", "方正小标宋_GBK.TTF"],
    "FZXiaoBiaoSong-B05": ["方正小标宋_GBK.TTF", "方正小标宋简体.ttf"],
    "FZXBS": ["方正小标宋_GBK.TTF", "方正小标宋简体.ttf"],
    # 方正大标宋
    "FZDBSK--GBK1-0": ["方正大标宋_GBK.ttf", "方正大标宋简体.ttf"],
    "FZDBSJW--GB1-0": ["方正大标宋_GBK.ttf"],
    # 方正书宋 / 宋体 / macOS 华文宋体
    "FZSSK--GBK1-0": ["方正书宋_GBK.TTF", "宋体_常规.ttc"],
    "FZSSJW--GB1-0": ["方正书宋_GBK.TTF", "宋体_常规.ttc"],
    "FZShuSong-Z01S": ["方正书宋_GBK.TTF", "宋体_常规.ttc"],
    "FZShuSong-Z01": ["方正书宋_GBK.TTF", "宋体_常规.ttc"],
    "SimSun": ["宋体_常规.ttc", "SimSun.ttf", "Songti.ttc"],
    "NSimSun": ["宋体_常规.ttc", "SimSun.ttf", "Songti.ttc"],
    "STSong": ["宋体_常规.ttc", "Songti.ttc", "方正书宋_GBK.TTF"],
    "STSongti-SC-Regular": ["Songti.ttc", "宋体_常规.ttc", "方正书宋_GBK.TTF"],
    "STSongti-SC-Bold": ["Songti.ttc", "宋体_常规.ttc", "方正书宋_GBK.TTF"],
    "STSongti-SC-Light": ["Songti.ttc", "宋体_常规.ttc", "方正书宋_GBK.TTF"],
    "STSongti-SC-Black": ["Songti.ttc", "宋体_常规.ttc", "方正书宋_GBK.TTF"],
    "SongtiSC-Regular": ["Songti.ttc", "宋体_常规.ttc", "方正书宋_GBK.TTF"],
    # 方正仿宋 / 仿宋
    "FangSong_GB2312": ["仿宋_常规.ttf", "MacFSGB2312.ttf", "方正仿宋_GBK.TTF", "方正仿宋简体.ttf"],
    "FangSong": ["仿宋_常规.ttf", "MacFSGB2312.ttf", "方正仿宋_GBK.TTF"],
    "FZFSK--GBK1-0": ["方正仿宋_GBK.TTF", "仿宋_常规.ttf", "MacFSGB2312.ttf"],
    "FZFSJW--GB1-0": ["方正仿宋简体.ttf", "方正仿宋_GBK.TTF", "仿宋_常规.ttf"],
    "FZFangSong-Z02S": ["方正仿宋简体.ttf", "方正仿宋_GBK.TTF", "仿宋_常规.ttf"],
    "FZFangSong-Z02": ["方正仿宋_GBK.TTF", "仿宋_常规.ttf"],
    "STFangsong": ["仿宋_常规.ttf", "STFangsong.ttf", "MacFSGB2312.ttf"],
    # 方正楷体 / 楷体 / macOS 华文楷体
    "KaiTi_GB2312": ["Kaiti_GB2312.ttf", "楷体_常规.ttf", "方正楷体_GBK.TTF", "方正楷体简体.TTF"],
    "KaiTi": ["楷体_常规.ttf", "Kaiti_GB2312.ttf", "方正楷体_GBK.TTF"],
    "FZKTK--GBK1-0": ["方正楷体_GBK.TTF", "楷体_常规.ttf", "Kaiti_GB2312.ttf"],
    "FZKTJW--GB1-0": ["方正楷体简体.TTF", "方正楷体_GBK.TTF", "Kaiti_GB2312.ttf"],
    "FZKai-Z03S": ["方正楷体简体.TTF", "方正楷体_GBK.TTF", "楷体_常规.ttf"],
    "FZKai-Z03": ["方正楷体_GBK.TTF", "楷体_常规.ttf"],
    "STKaiti": ["楷体_常规.ttf", "Kaiti_GB2312.ttf"],
    "STKaiti-SC-Regular": ["Kaiti.ttc", "Kaiti_GB2312.ttf", "楷体_常规.ttf", "方正楷体_GBK.TTF"],
    "STKaiti-SC-Bold": ["Kaiti.ttc", "Kaiti_GB2312.ttf", "楷体_常规.ttf", "方正楷体_GBK.TTF"],
    "KaitiSC-Regular": ["Kaiti.ttc", "Kaiti_GB2312.ttf", "楷体_常规.ttf", "方正楷体_GBK.TTF"],
    # 方正黑体 / 黑体 / macOS 华文黑体 & 苹方
    "SimHei": ["黑体_常规.ttf", "方正黑体_GBK.TTF", "方正黑体简体.TTF"],
    "FZHTK--GBK1-0": ["方正黑体_GBK.TTF", "黑体_常规.ttf"],
    "FZHTJW--GB1-0": ["方正黑体简体.TTF", "方正黑体_GBK.TTF", "黑体_常规.ttf"],
    "FZHei-B01S": ["方正黑体简体.TTF", "方正黑体_GBK.TTF", "黑体_常规.ttf"],
    "FZHei-B01": ["方正黑体_GBK.TTF", "黑体_常规.ttf"],
    "STHeiti": ["黑体_常规.ttf", "STHeiti Light.ttc"],
    "STHeitiSC-Light": ["STHeiti Light.ttc", "STHeiti Medium.ttc", "黑体_常规.ttf"],
    "STHeitiSC-Medium": ["STHeiti Medium.ttc", "STHeiti Light.ttc", "黑体_常规.ttf"],
    "HeitiSC-Light": ["STHeiti Light.ttc", "STHeiti Medium.ttc", "黑体_常规.ttf"],
    "HeitiSC-Medium": ["STHeiti Medium.ttc", "STHeiti Light.ttc", "黑体_常规.ttf"],
    "PingFangSC-Regular": ["PingFang.ttc", "思源黑体 CN Regular.otf", "msyh.ttc", "黑体_常规.ttf"],
    "PingFangSC-Medium": ["PingFang.ttc", "思源黑体 CN Medium.ttf", "msyh.ttc", "黑体_常规.ttf"],
    "PingFangSC-Semibold": ["PingFang.ttc", "思源黑体 CN Bold.otf", "msyhbd.ttc", "黑体_常规.ttf"],
    "PingFangSC-Light": ["PingFang.ttc", "msyhl.ttc", "黑体_常规.ttf"],
    # 微软雅黑
    "MicrosoftYaHei": ["msyh.ttc", "黑体_常规.ttf", "思源黑体 CN Regular.otf"],
    "MicrosoftYaHei-Bold": ["msyhbd.ttc", "黑体_常规.ttf", "思源黑体 CN Bold.otf"],
    "MicrosoftYaHeiLight": ["msyhl.ttc", "msyh.ttc"],
    # 思源系列
    "SourceHanSansCN-Regular": ["msyh.ttc", "思源黑体 CN Regular.otf"],
    "SourceHanSansCN-Bold": ["msyhbd.ttc", "思源黑体 CN Bold.otf"],
    "SourceHanSansCN-Medium": ["思源黑体 CN Medium.ttf", "msyh.ttc"],
}

_PDF_WHITESPACE = frozenset(b"\x00\t\n\x0c\r ")
_PDF_DELIMITERS = frozenset(b"()<>[]{}/%")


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


def is_cff_opentype(font_path: str) -> bool:
    """检测字体文件是否为 CFF OpenType ('OTTO')，此类字体不能直接作为 TrueType /FontFile2 嵌入。"""
    try:
        with open(font_path, "rb") as f:
            return f.read(4) == b"OTTO"
    except OSError:
        return False


def resolve_font_path(
    basefont: str,
    font_index: Dict[str, str],
    allow_cff: bool = True,
) -> Optional[str]:
    clean = strip_subset_prefix(basefont)
    # 1. 精确映射表
    for cand_key in (clean, clean.split(",")[0].strip()):
        cands = FONT_CANDIDATES.get(cand_key)
        if cands:
            for c in cands:
                hit = font_index.get(c.lower())
                if hit:
                    if not allow_cff and is_cff_opentype(hit):
                        continue
                    return hit
    # 2. 按文件名直接匹配（如去除空格、下划线）
    norm_target = re.sub(r"[\s_\-]+", "", clean).lower()
    for fn_lower, full_path in font_index.items():
        stem_norm = re.sub(r"[\s_\-]+", "", os.path.splitext(fn_lower)[0])
        if stem_norm == norm_target:
            if not allow_cff and is_cff_opentype(full_path):
                continue
            return full_path
    return None


def _decode_pdf_literal_inner(inner: bytes) -> bytes:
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
            if d == 0x0D:
                if i + 1 < n and inner[i + 1] == 0x0A:
                    i += 1
            elif d == 0x0A:
                pass
            elif d in esc_map:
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


def parse_pdf_string(token: bytes) -> bytes:
    if token.startswith(b"("):
        return _decode_pdf_literal_inner(token[1:-1])

    hx = re.sub(rb"\s", b"", token[1:-1])
    if len(hx) % 2:
        hx += b"0"
    try:
        return bytes.fromhex(hx.decode("ascii"))
    except ValueError:
        return b""


def _read_literal_string(raw: bytes, start: int) -> Tuple[bytes, int]:
    """从 '(' 位置读取支持平衡嵌套括号与转义的 PDF 字面字符串。"""
    n = len(raw)
    i = start + 1
    depth = 1
    buf_start = i
    while i < n:
        c = raw[i]
        if c == 0x5C:  # '\'
            i += 2
            continue
        if c == 0x28:  # '('
            depth += 1
        elif c == 0x29:  # ')'
            depth -= 1
            if depth == 0:
                return _decode_pdf_literal_inner(raw[buf_start:i]), i + 1
        i += 1
    return _decode_pdf_literal_inner(raw[buf_start:n]), n


def _read_hex_string(raw: bytes, start: int) -> Tuple[bytes, int]:
    """从 '<' 位置读取 PDF 十六进制字符串。"""
    end = raw.find(b">", start + 1)
    if end == -1:
        end = len(raw)
        next_pos = end
    else:
        next_pos = end + 1
    hx = re.sub(rb"\s", b"", raw[start + 1 : end])
    if len(hx) % 2:
        hx += b"0"
    try:
        return bytes.fromhex(hx.decode("ascii")), next_pos
    except ValueError:
        return b"", next_pos


def _skip_pdf_dict(raw: bytes, start: int) -> int:
    """跳过 '<< ... >>' 字典结构（支持嵌套与内部字符串/注释），避免误采属性字典中的字符串。"""
    n = len(raw)
    i = start + 2
    depth = 1
    while i < n and depth > 0:
        b = raw[i]
        if b == 0x25:  # '%'
            while i < n and raw[i] not in (0x0A, 0x0D):
                i += 1
        elif b == 0x28:  # '('
            _, i = _read_literal_string(raw, i)
        elif b == 0x3C:
            if i + 1 < n and raw[i + 1] == 0x3C:
                depth += 1
                i += 2
            else:
                _, i = _read_hex_string(raw, i)
        elif b == 0x3E and i + 1 < n and raw[i + 1] == 0x3E:
            depth -= 1
            i += 2
        else:
            i += 1
    return i


def iter_pdf_content_text_runs(raw_bytes: bytes) -> Iterable[Tuple[str, List[bytes]]]:
    """按 PDF 内容流词法状态机提取 (字体资源名, 待绘制字符串字节列表)。"""
    n = len(raw_bytes)
    i = 0
    current_font: Optional[str] = None
    last_name: Optional[str] = None
    pending_strings: List[bytes] = []
    array_depth = 0

    while i < n:
        b = raw_bytes[i]
        if b in _PDF_WHITESPACE:
            i += 1
            continue
        if b == 0x25:  # '%' 注释
            while i < n and raw_bytes[i] not in (0x0A, 0x0D):
                i += 1
            continue
        if b == 0x28:  # '(' 字面字符串
            val, i = _read_literal_string(raw_bytes, i)
            pending_strings.append(val)
            continue
        if b == 0x3C:  # '<' 字典或十六进制串
            if i + 1 < n and raw_bytes[i + 1] == 0x3C:
                i = _skip_pdf_dict(raw_bytes, i)
                pending_strings.clear()
                last_name = None
            else:
                val, i = _read_hex_string(raw_bytes, i)
                pending_strings.append(val)
            continue
        if b == 0x5B:  # '[' 数组开始
            array_depth += 1
            if array_depth == 1:
                pending_strings.clear()
            i += 1
            continue
        if b == 0x5D:  # ']' 数组结束
            array_depth = max(0, array_depth - 1)
            i += 1
            continue
        if b == 0x2F:  # '/' 名称
            j = i + 1
            while j < n and raw_bytes[j] not in _PDF_WHITESPACE and raw_bytes[j] not in _PDF_DELIMITERS:
                j += 1
            last_name = "/" + raw_bytes[i + 1 : j].decode("latin-1")
            i = j
            continue
        if b in _PDF_DELIMITERS:
            i += 1
            continue

        j = i + 1
        while j < n and raw_bytes[j] not in _PDF_WHITESPACE and raw_bytes[j] not in _PDF_DELIMITERS:
            j += 1
        word = raw_bytes[i:j]
        i = j

        # 数字操作数直接跳过，保留 pending_strings 和 last_name
        first = word[0]
        if (0x30 <= first <= 0x39) or first in (0x2B, 0x2D, 0x2E):
            try:
                float(word)
                continue
            except ValueError:
                pass

        if word == b"Tf":
            if last_name:
                current_font = last_name
            last_name = None
            pending_strings.clear()
        elif word in (b"Tj", b"TJ", b"'", b'"'):
            if current_font and pending_strings:
                yield current_font, list(pending_strings)
            pending_strings.clear()
            last_name = None
        else:
            pending_strings.clear()
            last_name = None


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
            for fname, str_bytes_list in iter_pdf_content_text_runs(raw_bytes):
                base = font_map.get(fname)
                if not base:
                    continue
                for b in str_bytes_list:
                    # 按 2 字节大端 UCS-2/UTF-16 读取码点，正确识别 UTF-16 代理对
                    i = 0
                    n = len(b)
                    while i + 1 < n:
                        w1 = (b[i] << 8) | b[i + 1]
                        if 0xD800 <= w1 <= 0xDBFF and i + 3 < n:
                            w2 = (b[i + 2] << 8) | b[i + 3]
                            if 0xDC00 <= w2 <= 0xDFFF:
                                cp = 0x10000 + ((w1 - 0xD800) << 10) + (w2 - 0xDC00)
                                used_by_base[base].add(cp)
                                i += 4
                                continue
                        if w1:
                            used_by_base[base].add(w1)
                        i += 2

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
    unused_unembedded: Set[str] = set()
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
                    cids = used_type0.get(base, set())
                    if not cids:
                        unused_unembedded.add(base)
                        continue
                    non_bmp = sorted(c for c in cids if c > 0xFFFF)
                    if non_bmp:
                        samples = ", ".join(f"U+{c:04X}" for c in non_bmp[:5])
                        unhandled.add(f"{base} (non-BMP codepoints: {samples})")
                        continue
                    fpath = resolve_font_path(base, font_index, allow_cff=False)
                    if not fpath:
                        if resolve_font_path(base, font_index, allow_cff=True):
                            unhandled.add(f"{base} (CFF OpenType .otf unsupported for FontFile2)")
                        else:
                            unmapped.add(base)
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
                fpath = resolve_font_path(base, font_index, allow_cff=False)
                if not fpath:
                    if resolve_font_path(base, font_index, allow_cff=True):
                        unhandled.add(f"{base} (CFF OpenType .otf unsupported for FontFile2)")
                    else:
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
        "unused_unembedded": sorted(unused_unembedded),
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
