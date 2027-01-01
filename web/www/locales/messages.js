// SPDX-License-Identifier: Apache-2.0
import en from "./en.js"
import coreMessages from "./core-messages.js"
import zhCN from "./zh-CN.js"
import de from "./de.js"
import ja from "./ja.js"
import { createTranslator } from "./translator.js"

export const { languages, matchLanguage, translate, translateStatus, translateTip, MessageError } = createTranslator({ en, "zh-CN": zhCN, de, ja }, coreMessages)
