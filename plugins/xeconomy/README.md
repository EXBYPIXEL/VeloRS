<p align="center">
  <img src="https://raw.githubusercontent.com/velors-mc/VeloRS/main/assets/logo.png" alt="VeloRS" width="640"/>
</p>

<h1 align="center">XEconomyAPI</h1>

<p align="center">
  <b>Economy system plugin for <a href="https://github.com/velors-mc/VeloRS">VeloRS</a> — part of the haedarXD plugin suite.</b><br/>
  Per-player balances, transaction history, top leaderboard, secure transfers and a service API for other plugins.
</p>

<p align="center">
  ⬇️ <a href="https://github.com/ThehaedarXD/XEconomyAPI/releases/latest">Download latest release</a> · 🧩 <a href="https://github.com/velors-mc/VeloRS">VeloRS core</a> · 💬 <a href="https://github.com/ThehaedarXD/XEconomyAPI/issues">Issues</a>
</p>

<p align="center">
  <a href="https://github.com/ThehaedarXD/XEconomyAPI">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/group/github/ThehaedarXD/XEconomyAPI/stars+github/ThehaedarXD/XEconomyAPI/license+github/ThehaedarXD/XEconomyAPI/last-commit.svg?variant=branded&size=xs" />
      <img alt="XEconomyAPI Stats" src="https://shieldcn.dev/group/github/ThehaedarXD/XEconomyAPI/stars+github/ThehaedarXD/XEconomyAPI/license+github/ThehaedarXD/XEconomyAPI/last-commit.svg?variant=branded&size=xs&mode=light" />
    </picture>
  </a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/-Rust-1c2130?style=flat-square&logo=rust&logoColor=f2b134" alt="Rust"/>
  <img src="https://img.shields.io/badge/-VeloRS%20Plugin-1c2130?style=flat-square&logo=plug&logoColor=e07a3f" alt="VeloRS Plugin"/>
  <img src="https://img.shields.io/badge/-Service%20API-1c2130?style=flat-square&logo=protocols.io&logoColor=3f7de0" alt="Service API"/>
  <img src="https://img.shields.io/badge/-KV%20Storage-1c2130?style=flat-square&logo=leveldb&logoColor=4fbf71" alt="KV Storage"/>
</p>

<br/>

<p align="center">
  <img src="https://raw.githubusercontent.com/velors-mc/VeloRS/main/assets/3.png" width="720" alt="VeloRS Minecraft Bedrock server"/>
</p>

<br/>

## Table of Contents

- [Overview](#overview)
- [Features](#features)
- [Commands](#commands)
- [Permissions](#permissions)
- [Validation & Safety](#validation--safety)
- [Service API](#service-api)
- [Storage](#storage)
- [Installation](#installation)
- [Configuration](#configuration)
- [Ecosystem](#ecosystem)
- [Support](#support)

## Overview

**XEconomyAPI** is the economy plugin of the haedarXD plugin suite for [VeloRS](https://github.com/velors-mc/VeloRS) — fast, multithreaded Minecraft Bedrock server software written in Rust.

It stores per-player balances, keeps a rolling transaction history, exposes admin commands for granting / taking / setting money, and provides a **service API** so other plugins (shop, bank, sell, rank, forms…) can query and modify balances without touching economy data directly.

## Features

| Category | Feature | Notes |
|---|---|---|
| Storage | KV-backed economy state | Single `economy_state` key, JSON structure |
| Balances | Per-player money | Normalized lowercase names, cap `9_000_000_000_000_000` |
| History | Rolling transaction log | Last 100 transactions kept |
| Leaderboard | Top 10 richest players | `/topmoney` |
| Transfers | Player-to-player payments | `/pay`, no self-pay, sufficient-funds check |
| Admin | Give / take / set | Gated by `xeconomy.admin` |
| Service | Plugin-facing API | `money`, `get_money`, `deposit`, `withdraw`, `transfer`, `pay` |
| Safety | Input validation | Name rules, amount rules, no negative balances |

## Commands

| Command | Description | Permission |
|---------|-------------|------------|
| `/mymoney` | Show your own balance (in-game only) | — |
| `/topmoney` | Show top 10 richest players | — |
| `/pay <player> <amount>` | Transfer money to another player | — |
| `/givemoney <player> <amount>` | Add money to a player | `xeconomy.admin` |
| `/takemoney <player> <amount>` | Remove money from a player | `xeconomy.admin` |
| `/setmoney <player> <amount>` | Set a player's balance | `xeconomy.admin` |

## Permissions

| Node | Description |
|------|-------------|
| `xeconomy.admin` | Access to `/givemoney`, `/takemoney`, `/setmoney` |

## Validation & Safety

- Player names: **1–16 characters**, only `[a-zA-Z0-9_]`
- Names are **normalized to lowercase** to prevent duplicate accounts
- **No self-payment**
- **No negative balances**
- Balance cap: `9_000_000_000_000_000`
- **Zero / negative amounts rejected**
- **Sufficient-funds check** before payment
- All transactions are logged (max 100 kept)

## Service API

Other plugins talk to XEconomyAPI through its service instead of reading economy data directly.

| Method | Purpose |
|--------|---------|
| `money` | Get balance |
| `get_money` | Get balance |
| `deposit` | Add money |
| `withdraw` | Remove money |
| `transfer` | Transfer money |
| `pay` | Transfer money |

**Example request**

```json
{ "player": "haedar" }
```

Example response

```json
{ "ok": true, "player": "haedar", "money": 50000 }
```

Contract note: the balance field in service responses is money, not balance. Consumer plugins must match this contract.

Storage

State is persisted as a single KV entry:

```rust
const STATE_KEY: &str = "economy_state";
```

Structure:

```json
{
  "moneys": {
    "haedar": 50000,
    "player1": 25000
  },
  "transactions": []
}
```

· moneys — per-player balances
· transactions — rolling history (last 100)

Installation

1. Copy libx_economy_api.so into the server's plugins/ folder
2. Copy velors-plugin.toml into the server's config folder
3. Copy config.toml and adjust as needed
4. Restart the server (or run reload from the console)

Configuration

See config.toml for available options.

Ecosystem

XEconomyAPI is one of the base plugins in the haedarXD suite. Other plugins consume its service instead of re-implementing economy logic.

Plugin Role
VeloRS Core server software (Rust)
DevTools Shared SDK / plugin infrastructure
XEconomyAPI (this repo) Economy service — money, transactions
XShopAPI Shop system (consumes XEconomyAPI)
XBankAPI Banking (consumes XEconomyAPI)
XSellAPI Selling system (consumes XEconomyAPI)
XRankAPI Ranks (consumes XEconomyAPI)
XFormAPI Shared UI / forms service
XWarpAPI Warps
XLoginAPI Login

Support

· 🐛 Issues: https://github.com/ThehaedarXD/XEconomyAPI/issues
· 💬 Discussions: https://github.com/ThehaedarXD/XEconomyAPI/discussions
· 🧩 VeloRS core: https://github.com/velors-mc/VeloRS
