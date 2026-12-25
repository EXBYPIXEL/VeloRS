<p align="center">
  <img src="https://raw.githubusercontent.com/EXBYPIXEL/VeloRS/main/assets/logo.png" alt="VeloRS" width="640"/>
</p>

<h1 align="center">XFormAPI</h1>

<p align="center">
  <b>Form &amp; UI service plugin for <a href="https://github.com/EXBYPIXEL/VeloRS">VeloRS</a> — part of the haedarXD plugin suite.</b><br/>
  Shared form and custom UI service for other plugins, with KV-backed form data and admin permission control.
</p>

<p align="center">
  ⬇️ <a href="https://github.com/ThehaedarXD/XFormAPI/releases/latest">Download latest release</a> · 🧩 <a href="https://github.com/EXBYPIXEL/VeloRS">VeloRS core</a> · 💬 <a href="https://github.com/ThehaedarXD/XFormAPI/issues">Issues</a>
</p>

<p align="center">
  <a href="https://github.com/ThehaedarXD/XFormAPI">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/group/github/ThehaedarXD/XFormAPI/stars+github/ThehaedarXD/XFormAPI/license+github/ThehaedarXD/XFormAPI/last-commit.svg?variant=branded&size=xs" />
      <img alt="XFormAPI Stats" src="https://shieldcn.dev/group/github/ThehaedarXD/XFormAPI/stars+github/ThehaedarXD/XFormAPI/license+github/ThehaedarXD/XFormAPI/last-commit.svg?variant=branded&size=xs&mode=light" />
    </picture>
  </a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/-Rust-1c2130?style=flat-square&logo=rust&logoColor=f2b134" alt="Rust"/>
  <img src="https://img.shields.io/badge/-VeloRS%20Plugin-1c2130?style=flat-square&logo=plug&logoColor=e07a3f" alt="VeloRS Plugin"/>
  <img src="https://img.shields.io/badge/-UI%20Forms-1c2130?style=flat-square&logo=protocols.io&logoColor=3f7de0" alt="UI Forms"/>
  <img src="https://img.shields.io/badge/-Service%20API-1c2130?style=flat-square&logo=leveldb&logoColor=4fbf71" alt="Service API"/>
</p>

<br/>

<p align="center">
  <img src="https://raw.githubusercontent.com/EXBYPIXEL/VeloRS/main/assets/3.png" width="720" alt="VeloRS Minecraft Bedrock server"/>
</p>

<br/>

## Overview

**XFormAPI** is the form &amp; UI service plugin of the haedarXD plugin suite for [VeloRS](https://github.com/EXBYPIXEL/VeloRS) — fast, multithreaded Minecraft Bedrock server software written in Rust.

It exposes a shared form and custom UI service so other plugins (shop, bank, sell, rank, economy…) can present forms and custom UI without re-implementing the UI layer. Form data is stored via KV.

## Features

| Category | Feature | Notes |
|---|---|---|
| UI | Form service | Shared form API for other plugins |
| UI | Custom UI | Custom JSON UI support |
| Storage | KV-backed form data | Persisted via KV |
| Services | Shared service | Exposes `xform` service |
| Admin | Permission-gated admin | `xform.admin` |

## Permissions

| Node | Description |
|------|-------------|
| `xform.admin` | Manage forms |

## Installation

1. Download `XFormAPI.zip`
2. Upload `XFormAPI.zip` to `plugins/`
3. Unzip `XFormAPI.zip`
4. Restart the server

## Config

See `config.toml` for available options.

## Ecosystem

XFormAPI is one of the base plugins in the haedarXD suite. Other plugins consume its service instead of re-implementing UI logic.

## Support

- 🐛 **Issues:** https://github.com/ThehaedarXD/XFormAPI/issues
- 💬 **Discussions:** https://github.com/ThehaedarXD/XFormAPI/discussions
- 🧩 **VeloRS core:** https://github.com/EXBYPIXEL/VeloRS
