// This file is part of Stratagram: https://github.com/shinsterneck/stratagram
// Copyright 2026 Shin Sterneck. Licensed under the Apache License, Version 2.0 (see LICENSE).
// SPDX-License-Identifier: Apache-2.0

import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts

// A field in the current color with its code; opens a list of colors and a color dialog.
Button {
    // The interface colors of the theme (given by main.qml).
    property var tc: ({ text: "#0f172a", muted: "#475569", muted2: "#64748b", faint: "#94a3b8", line: "#e2e8f0", alt: "#f1f5f9", base: "#ffffff", accent: "#2563eb", border: "#cbd5e1", drop: "#bfdbfe", dropParent: "#e0ecff", active: "#dbeafe" })
    property var translate: (key) => key
    id: root
    property string color: "#ffffff"
    property var swatches: []
    signal picked(string color)

    function ink(c) {
        if (!c) return root.tc.text
        const q = Qt.color(c)
        return 0.299 * q.r + 0.587 * q.g + 0.114 * q.b > 0.6 ? "#0f172a" : "#ffffff"
    }

    implicitHeight: 30
    onClicked: list.opened ? list.close() : list.open()
    background: Rectangle {
        radius: 4
        color: root.color || root.tc.base
        border.width: root.visualFocus || list.opened ? 2 : 1
        border.color: root.visualFocus || list.opened ? root.tc.accent : root.tc.border
    }
    contentItem: RowLayout {
        spacing: 6
        Label { Layout.fillWidth: true; text: root.color || "\u2014"; color: root.ink(root.color); font.family: "monospace" }
        Label { text: "\u25be"; color: root.ink(root.color) }
    }

    Popup {
        id: list
        y: root.height + 2
        width: root.width
        height: Math.min(implicitHeight, 320)
        margins: 8
        padding: 4
        background: Rectangle { color: root.tc.base; border.color: root.tc.border; radius: 4 }
        contentItem: ListView {
            implicitHeight: contentHeight
            clip: true
            spacing: 3
            boundsBehavior: Flickable.StopAtBounds
            model: root.swatches
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                required property string modelData
                width: ListView.view.width
                height: 26
                radius: 3
                color: modelData
                border.width: root.color.toLowerCase() === modelData ? 2 : 1
                border.color: root.color.toLowerCase() === modelData ? root.tc.accent : root.tc.faint
                Label {
                    anchors { left: parent.left; leftMargin: 8; verticalCenter: parent.verticalCenter }
                    text: parent.modelData
                    color: root.ink(parent.modelData)
                    font.family: "monospace"
                    font.bold: root.color.toLowerCase() === parent.modelData
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: { list.close(); root.picked(parent.modelData) }
                }
            }
            footer: ItemDelegate {
                width: ListView.view.width
                text: root.translate("property.customColor")
                onClicked: { list.close(); dialog.open() }
            }
        }
    }

    ColorDialog {
        id: dialog
        selectedColor: root.color || "#ffffff"
        onAccepted: root.picked(selectedColor.toString())
    }
}
