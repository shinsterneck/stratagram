// SPDX-License-Identifier: Apache-2.0
import en from "./en.mjs"
import coreMessages from "./core-messages.mjs"
import zhCN from "./zh-CN.mjs"
import de from "./de.mjs"
import ja from "./ja.mjs"
import { createTranslator } from "./translator.mjs"

export const { languages, matchLanguage, translate, translateStatus, translateTip, MessageError } = createTranslator({ en, "zh-CN": zhCN, de, ja }, coreMessages)
