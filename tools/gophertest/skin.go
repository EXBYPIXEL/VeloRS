package main

// Skin scenario (072-skin): joins with a distinctive login skin
// (or a broken/transparent one) and strictly asserts what the
// server relays back in PlayerList / PlayerSkin, decoded by
// gophertunnel protocol.Skin (strict: validate() checks image
// sizes). Field expectations mirror PocketMine
// ClientDataToSkinDataHelper + SkinData: JWT documents
// (resource patch / geometry / engine version / animation data)
// arrive as RAW bytes, not base64; PlayFabID blanked; FullID a
// present unique UUID; Trusted/PrimaryUser/OverrideAppearance
// true. Missing/invalid skin must come back as a valid opaque
// Steve (64x64, geometry.humanoid.custom), never transparent.
//
// Timing (the EXBY regression): the own PlayerList entry must
// arrive BEFORE PlayStatus PLAYER_SPAWN (PocketMine
// PreSpawnPacketHandler::syncPlayerList; old Python
// send_pre_spawn), and a PlayerSkin update must follow spawn.
// Against a server that still sends the first own PlayerList as
// staggered heavy step 2 (spawn+9s) those two assertions FAIL by
// design; the field assertions should still pass.

import (
	"bytes"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"strings"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// skinObs is one decoded PlayerList entry / PlayerSkin skin.
type skinObs struct {
	at       time.Time
	kind     string // "playerlist" | "playerskin"
	action   byte
	username string
	uuid     string
	skin     protocol.Skin
}

// sentSkin is what the scenario put in the login ClientData.
type sentSkin struct {
	mode     string
	skinID   string
	pixels   []byte
	cape     []byte
	patch    []byte
	geometry []byte
}

func skinPattern(w, h int, seed byte) []byte {
	data := make([]byte, w*h*4)
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			i := (y*w + x) * 4
			data[i] = byte(x*4) ^ seed
			data[i+1] = byte(y*4) ^ seed
			data[i+2] = 128 ^ seed
			data[i+3] = 255
		}
	}
	return data
}

// makeSkinClientData builds login ClientData for -skin-mode.
// custom: valid 64x64 skin + 64x32 cape, base64 documents as a
// real client sends them. invalid: wrong-size pixels + orphan
// CapeId + premium/persona flags. transparent: all-zero pixels.
func makeSkinClientData(mode string) (login.ClientData, *sentSkin) {
	patch := []byte(`{"geometry":{"default":"geometry.humanoid.custom"}}`)
	geometry := []byte(`{"format_version":"1.12.0","minecraft:geometry":[]}`)
	sent := &sentSkin{mode: mode, patch: patch, geometry: geometry}
	cd := login.ClientData{
		ArmSize:             "wide",
		SkinColour:          "#b37b62",
		SkinResourcePatch:   base64.StdEncoding.EncodeToString(patch),
		SkinGeometry:        base64.StdEncoding.EncodeToString(geometry),
		SkinGeometryVersion: base64.StdEncoding.EncodeToString([]byte("1.12.0")),
	}
	switch mode {
	case "invalid":
		sent.skinID = "gophertest-broken"
		sent.pixels = skinPattern(10, 10, 0x5a) // 400B, not a skin size
		cd.SkinID = sent.skinID
		cd.SkinData = base64.StdEncoding.EncodeToString(sent.pixels)
		cd.SkinImageWidth = 64
		cd.SkinImageHeight = 64
		cd.CapeID = "orphan-cape"
		cd.PremiumSkin = true
		cd.PersonaSkin = true
	case "transparent":
		sent.skinID = "gophertest-transparent"
		sent.pixels = make([]byte, 64*64*4)
		cd.SkinID = sent.skinID
		cd.SkinData = base64.StdEncoding.EncodeToString(sent.pixels)
		cd.SkinImageWidth = 64
		cd.SkinImageHeight = 64
	default: // custom
		sent.mode = "custom"
		sent.skinID = "gophertest-custom"
		sent.pixels = skinPattern(64, 64, 0x33)
		sent.cape = skinPattern(64, 32, 0xa5)
		cd.SkinID = sent.skinID
		cd.PlayFabID = "0123456789abcdef"
		cd.SkinData = base64.StdEncoding.EncodeToString(sent.pixels)
		cd.SkinImageWidth = 64
		cd.SkinImageHeight = 64
		cd.CapeData = base64.StdEncoding.EncodeToString(sent.cape)
		cd.CapeImageWidth = 64
		cd.CapeImageHeight = 32
		cd.CapeID = "gophertest-cape"
	}
	return cd, sent
}

// observeSkin records decoded skins. Called from observe() with
// st.mu already held; must not lock again.
func observeSkin(st *state, pk packet.Packet) {
	switch p := pk.(type) {
	case *packet.PlayerList:
		for _, e := range p.Entries {
			st.skinObs = append(st.skinObs, skinObs{
				at: time.Now(), kind: "playerlist", action: p.ActionType,
				username: e.Username, uuid: e.UUID.String(), skin: e.Skin,
			})
			fmt.Printf("SKIN playerlist action=%d user=%q uuid=%s id=%q full=%q %dx%d data=%dB cape=%dx%d/%dB arm=%q trusted=%v override=%v primary=%v premium=%v persona=%v patch=%s\n",
				p.ActionType, e.Username, e.UUID, e.Skin.SkinID, e.Skin.FullID,
				e.Skin.SkinImageWidth, e.Skin.SkinImageHeight, len(e.Skin.SkinData),
				e.Skin.CapeImageWidth, e.Skin.CapeImageHeight, len(e.Skin.CapeData),
				e.Skin.ArmSize, e.Skin.Trusted, e.Skin.OverrideAppearance,
				e.Skin.PrimaryUser, e.Skin.PremiumSkin, e.Skin.PersonaSkin,
				string(e.Skin.SkinResourcePatch))
		}
	case *packet.PlayerSkin:
		st.skinObs = append(st.skinObs, skinObs{
			at: time.Now(), kind: "playerskin",
			uuid: p.UUID.String(), skin: p.Skin,
		})
		fmt.Printf("SKIN playerskin uuid=%s id=%q full=%q %dx%d data=%dB trusted=%v override=%v\n",
			p.UUID, p.Skin.SkinID, p.Skin.FullID,
			p.Skin.SkinImageWidth, p.Skin.SkinImageHeight, len(p.Skin.SkinData),
			p.Skin.Trusted, p.Skin.OverrideAppearance)
	}
}

func hashPrefix(data []byte) string {
	sum := sha256.Sum256(data)
	return fmt.Sprintf("%x", sum[:4])
}

func assertSkin(st *state, inbound []pktEvent, start time.Time,
	name, uuid string, sent *sentSkin,
	add func(string, bool, string)) {
	st.mu.Lock()
	obs := append([]skinObs(nil), st.skinObs...)
	st.mu.Unlock()

	var own []skinObs
	for _, o := range obs {
		if o.kind == "playerskin" || (o.action == packet.PlayerListActionAdd && o.username == name) {
			own = append(own, o)
		}
	}
	add("skin-own-entry-present", len(own) > 0,
		fmt.Sprintf("own skin observations=%d of %d", len(own), len(obs)))
	if len(own) == 0 {
		return
	}
	first := own[0]
	sk := first.skin
	add("skin-uuid-matches-login", strings.EqualFold(first.uuid, uuid),
		fmt.Sprintf("entry uuid=%s login uuid=%s", first.uuid, uuid))
	add("skin-trusted-override-primary",
		sk.Trusted && sk.OverrideAppearance && sk.PrimaryUser,
		fmt.Sprintf("trusted=%v override=%v primary=%v",
			sk.Trusted, sk.OverrideAppearance, sk.PrimaryUser))
	add("skin-playfab-blanked", sk.PlayFabID == "",
		fmt.Sprintf("playFabID=%q", sk.PlayFabID))
	add("skin-fullid-present-uuid", len(sk.FullID) == 36 && sk.FullID != sk.SkinID,
		fmt.Sprintf("fullID=%q skinID=%q", sk.FullID, sk.SkinID))
	// Resource patch must be raw JSON naming the default geometry,
	// not the base64 text the client sent in the login JWT.
	var patchDoc map[string]any
	patchErr := json.Unmarshal(sk.SkinResourcePatch, &patchDoc)
	_, hasGeometry := patchDoc["geometry"]
	add("skin-resource-patch-raw-json", patchErr == nil && hasGeometry,
		fmt.Sprintf("patch=%s err=%v", string(sk.SkinResourcePatch), patchErr))
	add("skin-data-size-matches-dims",
		int(sk.SkinImageWidth)*int(sk.SkinImageHeight)*4 == len(sk.SkinData) &&
			len(sk.SkinData) > 0,
		fmt.Sprintf("%dx%d data=%dB sha=%s",
			sk.SkinImageWidth, sk.SkinImageHeight, len(sk.SkinData),
			hashPrefix(sk.SkinData)))
	opaque := false
	for i := 3; i < len(sk.SkinData); i += 4 {
		if sk.SkinData[i] != 0 {
			opaque = true
			break
		}
	}
	add("skin-not-transparent", opaque, "some pixel alpha != 0")
	add("skin-engine-version-present", len(sk.GeometryDataEngineVersion) > 0,
		fmt.Sprintf("version=%q", string(sk.GeometryDataEngineVersion)))

	if sent != nil && sent.mode == "custom" {
		add("skin-id-relayed", sk.SkinID == sent.skinID,
			fmt.Sprintf("skinID=%q sent=%q", sk.SkinID, sent.skinID))
		add("skin-pixels-relayed-exact", bytes.Equal(sk.SkinData, sent.pixels),
			fmt.Sprintf("sha=%s sent sha=%s", hashPrefix(sk.SkinData), hashPrefix(sent.pixels)))
		add("skin-cape-relayed-exact",
			sk.CapeImageWidth == 64 && sk.CapeImageHeight == 32 &&
				bytes.Equal(sk.CapeData, sent.cape) && sk.CapeID == "gophertest-cape",
			fmt.Sprintf("cape=%dx%d %dB sha=%s id=%q",
				sk.CapeImageWidth, sk.CapeImageHeight, len(sk.CapeData),
				hashPrefix(sk.CapeData), sk.CapeID))
		add("skin-geometry-raw-json", bytes.Equal(sk.SkinGeometry, sent.geometry),
			fmt.Sprintf("geometry=%s", string(sk.SkinGeometry)))
		add("skin-arm-wide", sk.ArmSize == "wide", fmt.Sprintf("arm=%q", sk.ArmSize))
	}
	if sent != nil && sent.mode != "custom" {
		// Steve fallback: valid classic skin, no leftover flags.
		px := func(x, y int) []byte {
			i := (y*64 + x) * 4
			if i+4 > len(sk.SkinData) {
				return nil
			}
			return sk.SkinData[i : i+4]
		}
		add("skin-steve-fallback-dims",
			sk.SkinImageWidth == 64 && sk.SkinImageHeight == 64,
			fmt.Sprintf("%dx%d", sk.SkinImageWidth, sk.SkinImageHeight))
		add("skin-steve-fallback-geometry",
			strings.Contains(string(sk.SkinResourcePatch), "geometry.humanoid.custom") &&
				sk.ArmSize == "wide",
			fmt.Sprintf("patch=%s arm=%q", string(sk.SkinResourcePatch), sk.ArmSize))
		add("skin-steve-fallback-pixels",
			bytes.Equal(px(24, 26), []byte{0, 168, 168, 255}) && // shirt
				bytes.Equal(px(10, 12), []byte{82, 61, 137, 255}), // eye iris
			fmt.Sprintf("shirt px=%v eye px=%v", px(24, 26), px(10, 12)))
		add("skin-steve-fallback-no-flags-cape",
			!sk.PremiumSkin && !sk.PersonaSkin && len(sk.CapeData) == 0 && sk.CapeID == "",
			fmt.Sprintf("premium=%v persona=%v cape=%dB capeID=%q",
				sk.PremiumSkin, sk.PersonaSkin, len(sk.CapeData), sk.CapeID))
	}

	// Timing: first PlayerList before PLAYER_SPAWN PlayStatus
	// (the second inbound PlayStatus: login success, then spawn),
	// and a PlayerSkin update after spawn. Recorder timestamps are
	// true arrival times, including pre-spawn packets buffered by
	// gophertunnel until after DoSpawn.
	playStatusSeen := 0
	spawnIdx, listIdx := -1, -1
	var spawnAt, listAt time.Time
	for i, ev := range inbound {
		if ev.id == packet.IDPlayStatus {
			playStatusSeen++
			if playStatusSeen == 2 && spawnIdx < 0 {
				spawnIdx, spawnAt = i, ev.at
			}
		}
		if ev.id == packet.IDPlayerList && listIdx < 0 {
			listIdx, listAt = i, ev.at
		}
	}
	add("skin-playerlist-before-player-spawn",
		listIdx >= 0 && spawnIdx >= 0 && listIdx < spawnIdx,
		fmt.Sprintf("playerlist idx=%d t+%.2fs, player-spawn idx=%d t+%.2fs (pre-hook server sends own PlayerList at spawn+9s and FAILS this)",
			listIdx, listAt.Sub(start).Seconds(), spawnIdx, spawnAt.Sub(start).Seconds()))
	hasPlayerSkin := false
	for _, o := range obs {
		if o.kind == "playerskin" {
			hasPlayerSkin = true
		}
	}
	add("skin-playerskin-update-after-spawn", hasPlayerSkin,
		"PlayerSkin (0x5D) received; required post-spawn refresh hook")
}
