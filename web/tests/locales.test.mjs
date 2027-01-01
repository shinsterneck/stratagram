// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict"
import test from "node:test"
import { MessageError, matchLanguage, translate, translateStatus, translateTip } from "../www/locales/messages.js"
import { createTranslator } from "../www/locales/translator.js"
import en from "../www/locales/en.js"
import coreMessages from "../www/locales/core-messages.js"
import zhCN from "../www/locales/zh-CN.js"
import de from "../www/locales/de.js"
import ja from "../www/locales/ja.js"

test("pick the first supported language and fall back to English", () => {
    assert.equal(matchLanguage(["fr-FR", "zh-Hans-CN", "en-US"]), "zh-CN")
    assert.equal(matchLanguage(["en-US", "zh-CN"]), "en")
    assert.equal(matchLanguage(["fr-FR"]), "en")
    assert.equal(matchLanguage(["de-AT", "en-US"]), "de")
    assert.equal(matchLanguage(["ja-JP", "en-US"]), "ja")
    assert.equal(translate("fr", "file.save"), "Save")
    assert.equal(translate("zh-CN", "file.save"), "保存")
    assert.equal(translate("de", "file.save"), "Speichern")
    assert.equal(translate("ja", "file.save"), "保存")
})

test("English-only additions work in a partially translated catalog", () => {
    const partial = createTranslator({ en, "zh-CN": { "language.name": "简体中文" } }, coreMessages)
    assert.equal(partial.translate("zh-CN", "file.save"), "Save")
    assert.equal(partial.translate("zh-CN", "status.exported", { name: "图.svg" }), "Exported 图.svg")
})

test("translations use known keys and retain named parameters", () => {
    const parameters = text => [...new Set(text.match(/\{\w+\}/g) || [])].sort()
    for (const [key, translation] of [...Object.entries(zhCN), ...Object.entries(de), ...Object.entries(ja)]) {
        assert.ok(Object.hasOwn(en, key), key)
        assert.deepEqual(parameters(translation), parameters(en[key]), key)
    }
    for (const [key, format] of Object.entries(coreMessages)) {
        assert.ok(Object.hasOwn(en, key), key)
        assert.deepEqual(parameters(format), parameters(en[key]), key)
    }
})

test("names inside status messages and cable labels stay verbatim", () => {
    const name = "Save {name} $&"
    for (const text of ["Saved as defaults for all templates in config [frame].", "Opened a dialog", "Exported all sheets"]) {
        assert.equal(translateStatus("zh-CN", text), text)
    }
    assert.equal(translate("zh-CN", "status.exported", { name }), "已导出 " + name)
    assert.equal(translateStatus("en", "Saved " + name), "Saved " + name)
    const lines = ["Router  ⟷  Save", "Through hidden devices (2 cables)", "IPsec tunnel · Delete"]
    assert.deepEqual(translateTip("zh-CN", lines), [lines[0], "经过隐藏设备（2 条线缆）", "IPsec 隧道 · Delete"])
})

test("nested application errors retranslate while external errors keep their literal details", () => {
    for (const [key, reason] of [
        ["status.pngFailed", "error.svg"],
        ["status.netboxFailed", "error.permission"],
        ["status.saveFailed", "error.netboxPermission"],
    ]) {
        const values = { error: new MessageError(reason) }
        for (const lang of ["zh-CN", "en", "zh-CN"]) {
            assert.equal(translate(lang, key, values), translate(lang, key, { error: translate(lang, reason) }))
        }
    }
    const detail = "api {name}: 503"
    assert.equal(translate("zh-CN", "status.saveFailed", { error: new Error(detail) }), "保存失败：" + detail)
})

test("NetBox refresh reports the renamed group without splitting its punctuation", () => {
    const name = '归档, "东京"'
    const status = 'From NetBox: 1 new device, 2 gone (on the layer ' + JSON.stringify(name) + ').'
    assert.equal(translateStatus("zh-CN", status), '已从 NetBox 同步：新增 1 台设备、2 项已移至“' + name + '”图层。')
})
