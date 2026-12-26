# Architecture Overview — stb_image_nrp

> Keep this document concise and high-signal so any engineer or coding agent can understand the system in one read. Update it when boundaries or data flows change.

## System Summary

Modular `#![no_std]` + `alloc` image decoder crate with per-format readers (`png.rs`, `jpeg.rs`, `gif.rs`, `bmp.rs`, `tga.rs`, `psd.rs`, `pnm.rs`, `hdr.rs`, `pic.rs`), `zlib.rs` (with optional `libdeflate_nrp` acceleration), and `color.rs`/`exif.rs` metadata parsers.

## Components & Boundaries

| Component | Location | Responsibility |
| :--- | :--- | :--- |
| _TBD_ | _TBD_ | _Populate as core modules are created._ |

## Key Invariants & Contracts

Zero default dependencies, `#![forbid(unsafe_code)]`, `#![no_std]` + `alloc` compatibility, checked buffer-size arithmetic on untrusted image headers, and pixel/error parity with `stb_image.h` v2.32.

## External Integrations & Data Stores

- _List external APIs, databases, queues, or third-party services as they are added._

## Decision History

Significant architectural choices are recorded in [`docs/decisions/`](./decisions/0000-template.md).
