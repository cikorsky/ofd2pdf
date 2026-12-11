import os
import sys
import tempfile
import unittest
from pathlib import Path

import pypdf
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from pypdf.generic import (
    ArrayObject,
    DecodedStreamObject,
    DictionaryObject,
    NameObject,
    NumberObject,
    TextStringObject,
)

sys.path.insert(0, os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "python")))
import embed_fonts  # noqa: E402


def create_minimal_ttf(out_path: Path, family_name: str = "TestFont") -> None:
    glyph_order = [".notdef", "uni4E2D", "uni6587", "uni516C"]
    cmap = {
        0x4E2D: "uni4E2D",
        0x6587: "uni6587",
        0x516C: "uni516C",
    }
    for cp in range(0x20, 0x7F):
        gname = f"u{cp:04X}"
        glyph_order.append(gname)
        cmap[cp] = gname

    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(glyph_order)
    fb.setupCharacterMap(cmap)

    glyf = {}
    hmtx = {}
    for gname in glyph_order:
        pen = TTGlyphPen(None)
        pen.moveTo((100, 0))
        pen.lineTo((100, 700))
        pen.lineTo((600, 700))
        pen.lineTo((600, 0))
        pen.closePath()
        glyf[gname] = pen.glyph()
        hmtx[gname] = (1000, 100)

    fb.setupGlyf(glyf)
    fb.setupHorizontalMetrics(hmtx)
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": family_name, "styleName": "Regular"})
    fb.setupOS2()
    fb.setupPost()
    fb.save(str(out_path))


def add_unembedded_type0_font(
    writer: pypdf.PdfWriter,
    base_font: str,
    encoding: str = "/UniGB-UCS2-H",
):
    fd = DictionaryObject(
        {
            NameObject("/Type"): NameObject("/FontDescriptor"),
            NameObject("/FontName"): NameObject(f"/{base_font}"),
            NameObject("/Flags"): NumberObject(4),
            NameObject("/FontBBox"): ArrayObject(
                [NumberObject(0), NumberObject(-200), NumberObject(1000), NumberObject(800)]
            ),
            NameObject("/ItalicAngle"): NumberObject(0),
            NameObject("/Ascent"): NumberObject(800),
            NameObject("/Descent"): NumberObject(-200),
            NameObject("/CapHeight"): NumberObject(700),
            NameObject("/StemV"): NumberObject(80),
        }
    )
    fd_ref = writer._add_object(fd)

    cid_font = DictionaryObject(
        {
            NameObject("/Type"): NameObject("/Font"),
            NameObject("/Subtype"): NameObject("/CIDFontType2"),
            NameObject("/BaseFont"): NameObject(f"/{base_font}"),
            NameObject("/CIDSystemInfo"): DictionaryObject(
                {
                    NameObject("/Registry"): TextStringObject("Adobe"),
                    NameObject("/Ordering"): TextStringObject("GB1"),
                    NameObject("/Supplement"): NumberObject(2),
                }
            ),
            NameObject("/FontDescriptor"): fd_ref,
        }
    )
    cid_ref = writer._add_object(cid_font)

    type0 = DictionaryObject(
        {
            NameObject("/Type"): NameObject("/Font"),
            NameObject("/Subtype"): NameObject("/Type0"),
            NameObject("/BaseFont"): NameObject(f"/{base_font}"),
            NameObject("/Encoding"): NameObject(encoding),
            NameObject("/DescendantFonts"): ArrayObject([cid_ref]),
        }
    )
    return writer._add_object(type0)


def add_unembedded_truetype_font(writer: pypdf.PdfWriter, base_font: str):
    fd = DictionaryObject(
        {
            NameObject("/Type"): NameObject("/FontDescriptor"),
            NameObject("/FontName"): NameObject(f"/{base_font}"),
            NameObject("/Flags"): NumberObject(32),
            NameObject("/FontBBox"): ArrayObject(
                [NumberObject(0), NumberObject(-200), NumberObject(1000), NumberObject(800)]
            ),
            NameObject("/ItalicAngle"): NumberObject(0),
            NameObject("/Ascent"): NumberObject(800),
            NameObject("/Descent"): NumberObject(-200),
            NameObject("/CapHeight"): NumberObject(700),
            NameObject("/StemV"): NumberObject(80),
        }
    )
    fd_ref = writer._add_object(fd)
    tt_font = DictionaryObject(
        {
            NameObject("/Type"): NameObject("/Font"),
            NameObject("/Subtype"): NameObject("/TrueType"),
            NameObject("/BaseFont"): NameObject(f"/{base_font}"),
            NameObject("/Encoding"): NameObject("/WinAnsiEncoding"),
            NameObject("/FirstChar"): NumberObject(32),
            NameObject("/LastChar"): NumberObject(122),
            NameObject("/FontDescriptor"): fd_ref,
        }
    )
    return writer._add_object(tt_font)


class EmbedFontsUnitTest(unittest.TestCase):
    def test_strip_subset_prefix(self):
        self.assertEqual(embed_fonts.strip_subset_prefix("/ABCDEF+FZXBSK--GBK1-0"), "FZXBSK--GBK1-0")
        self.assertEqual(embed_fonts.strip_subset_prefix("FangSong_GB2312"), "FangSong_GB2312")

    def test_build_font_index_and_resolve_with_custom_dirs(self):
        with tempfile.TemporaryDirectory() as primary, tempfile.TemporaryDirectory() as extra:
            (Path(primary) / "方正小标宋_GBK.TTF").write_bytes(b"primary")
            (Path(primary) / "仿宋_常规.ttf").write_bytes(b"primary-fs")
            # extra dir 优先级高于 primary，且补充新字体
            (Path(extra) / "方正小标宋_GBK.TTF").write_bytes(b"extra-override")
            (Path(extra) / "Kaiti_GB2312.ttf").write_bytes(b"kaiti")

            idx = embed_fonts.build_font_index(search_dirs=[primary], extra_dirs=[extra])
            self.assertEqual(
                embed_fonts.resolve_font_path("FZXBSK--GBK1-0", idx),
                os.path.join(extra, "方正小标宋_GBK.TTF"),
            )
            self.assertEqual(
                embed_fonts.resolve_font_path("FangSong_GB2312", idx),
                os.path.join(primary, "仿宋_常规.ttf"),
            )
            self.assertEqual(
                embed_fonts.resolve_font_path("KaiTi_GB2312", idx),
                os.path.join(extra, "Kaiti_GB2312.ttf"),
            )
            self.assertIsNone(embed_fonts.resolve_font_path("NonExistentFont", idx))

    def test_check_fonts_reports_resolved_and_missing(self):
        with tempfile.TemporaryDirectory() as font_dir:
            (Path(font_dir) / "黑体_常规.ttf").write_bytes(b"simhei")
            report = embed_fonts.check_fonts(search_dirs=[font_dir])
            self.assertEqual(report["indexed_count"], 1)
            self.assertEqual(
                report["fonts"]["SimHei"],
                os.path.join(font_dir, "黑体_常规.ttf"),
            )
            self.assertIsNone(report["fonts"]["FZXBSK--GBK1-0"])

    def test_build_tounicode_cmap(self):
        cmap = embed_fonts.build_tounicode_cmap([0x4E2D, 0x6587]).decode("ascii")
        self.assertIn("<4E2D> <4E2D>", cmap)
        self.assertIn("<6587> <6587>", cmap)
        self.assertIn("2 beginbfchar", cmap)

    def test_content_stream_parser_handles_nested_parens_comments_and_dicts(self):
        stream = (
            b"% /F9 12 Tf <4E2D> Tj\n"
            b"BT\n"
            b"/F1 12 Tf\n"
            b"/Span << /ActualText <516C> >> BDC\n"
            b"(\x4e\x2d(\x65\x87)) Tj\n"
            b"[ <6587> -20 <516C> ] TJ\n"
            b"EMC\n"
            b"ET\n"
        )
        runs = list(embed_fonts.iter_pdf_content_text_runs(stream))
        self.assertEqual(len(runs), 2)
        self.assertEqual(runs[0][0], "/F1")
        self.assertEqual(runs[0][1], [b"\x4e\x2d(\x65\x87)"])
        self.assertEqual(runs[1][0], "/F1")
        self.assertEqual(runs[1][1], [b"\x65\x87", b"\x51\x6c"])

    def test_process_pdf_end_to_end_type0_form_xobject_and_truetype(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            font_dir = tmp_path / "fonts"
            font_dir.mkdir()
            create_minimal_ttf(font_dir / "方正小标宋_GBK.TTF", "FZXBSK")
            create_minimal_ttf(font_dir / "SampleLatin.ttf", "SampleLatin")

            writer = pypdf.PdfWriter()
            page = writer.add_blank_page(width=595, height=842)
            type0_ref = add_unembedded_type0_font(writer, "FZXBSK--GBK1-0")
            unused_type0_ref = add_unembedded_type0_font(writer, "UnusedMissingFont")
            tt_ref = add_unembedded_truetype_font(writer, "SampleLatin")

            form_stream = DecodedStreamObject()
            form_stream.set_data(b"BT /F1 14 Tf <516C> Tj ET")
            form_stream[NameObject("/Type")] = NameObject("/XObject")
            form_stream[NameObject("/Subtype")] = NameObject("/Form")
            form_stream[NameObject("/BBox")] = ArrayObject(
                [NumberObject(0), NumberObject(0), NumberObject(100), NumberObject(100)]
            )
            form_stream[NameObject("/Resources")] = DictionaryObject(
                {NameObject("/Font"): DictionaryObject({NameObject("/F1"): type0_ref})}
            )
            form_ref = writer._add_object(form_stream)

            cs1 = DecodedStreamObject()
            cs1.set_data(b"BT /F1 16 Tf <4E2D> Tj ET")
            cs2 = DecodedStreamObject()
            cs2.set_data(b"BT /F1 16 Tf [<6587>] TJ ET /Fm1 Do BT /F3 12 Tf (ABC) Tj ET")
            page[NameObject("/Contents")] = ArrayObject(
                [writer._add_object(cs1), writer._add_object(cs2)]
            )
            page[NameObject("/Resources")] = DictionaryObject(
                {
                    NameObject("/Font"): DictionaryObject(
                        {
                            NameObject("/F1"): type0_ref,
                            NameObject("/F2"): unused_type0_ref,
                            NameObject("/F3"): tt_ref,
                        }
                    ),
                    NameObject("/XObject"): DictionaryObject({NameObject("/Fm1"): form_ref}),
                }
            )

            src_pdf = tmp_path / "input.pdf"
            dst_pdf = tmp_path / "output.pdf"
            with open(src_pdf, "wb") as f:
                writer.write(f)

            res = embed_fonts.process_pdf(str(src_pdf), str(dst_pdf), extra_font_dirs=[str(font_dir)])
            self.assertEqual(res["status"], "ok")
            self.assertTrue(res["modified"])
            self.assertIn("FZXBSK--GBK1-0(Type0)", res["embedded"])
            self.assertIn("SampleLatin(TrueType)", res["embedded"])
            self.assertEqual(res["unused_unembedded"], ["UnusedMissingFont"])
            self.assertEqual(res["unhandled"], [])

            reader = pypdf.PdfReader(str(dst_pdf))
            fonts = reader.pages[0]["/Resources"]["/Font"]
            f1 = fonts["/F1"].get_object()
            self.assertEqual(str(f1["/Encoding"]), "/Identity-H")
            self.assertIn("/ToUnicode", f1)
            df = f1["/DescendantFonts"][0].get_object()
            self.assertIn("/CIDToGIDMap", df)
            self.assertIn("/FontFile2", df["/FontDescriptor"].get_object())
            self.assertIn("/FontFile2", fonts["/F3"].get_object()["/FontDescriptor"].get_object())
            extracted = reader.pages[0].extract_text()
            self.assertIn("中", extracted)
            self.assertIn("文", extracted)

    def test_process_pdf_rejects_cff_otf_and_non_bmp_surrogate_pairs(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            font_dir = tmp_path / "fonts"
            font_dir.mkdir()
            (font_dir / "CustomCffOnlyFont.otf").write_bytes(b"OTTO\x00\x0cdummy")
            create_minimal_ttf(font_dir / "方正小标宋_GBK.TTF", "FZXBSK")

            writer = pypdf.PdfWriter()
            page = writer.add_blank_page(width=595, height=842)
            otf_type0 = add_unembedded_type0_font(writer, "CustomCffOnlyFont")
            non_bmp_type0 = add_unembedded_type0_font(
                writer, "FZXBSK--GBK1-0", encoding="/UniGB-UTF16-H"
            )

            cs = DecodedStreamObject()
            cs.set_data(b"BT /F1 12 Tf <4E2D> Tj /F2 12 Tf <D840DC00> Tj ET")
            page[NameObject("/Contents")] = writer._add_object(cs)
            page[NameObject("/Resources")] = DictionaryObject(
                {
                    NameObject("/Font"): DictionaryObject(
                        {
                            NameObject("/F1"): otf_type0,
                            NameObject("/F2"): non_bmp_type0,
                        }
                    )
                }
            )

            src_pdf = tmp_path / "edge.pdf"
            dst_pdf = tmp_path / "edge_out.pdf"
            with open(src_pdf, "wb") as f:
                writer.write(f)

            res = embed_fonts.process_pdf(str(src_pdf), str(dst_pdf), extra_font_dirs=[str(font_dir)])
            self.assertFalse(res["modified"])
            self.assertTrue(any("CFF OpenType .otf" in item for item in res["unhandled"]))
            self.assertTrue(any("non-BMP codepoints: U+20000" in item for item in res["unhandled"]))


if __name__ == "__main__":
    unittest.main()
