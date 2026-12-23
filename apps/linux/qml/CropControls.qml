pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Turns, mirrors, straightens and cuts a photo to a ratio.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    readonly property var ratios: [
        { value: PhotoEditor.Ratio.Free, label: qsTr("Free") },
        { value: PhotoEditor.Ratio.Original, label: qsTr("Original") },
        { value: PhotoEditor.Ratio.Square, label: qsTr("Square") },
        { value: PhotoEditor.Ratio.FourToThree, label: "4:3" },
        { value: PhotoEditor.Ratio.ThreeToTwo, label: "3:2" },
        { value: PhotoEditor.Ratio.SixteenToNine, label: "16:9" }
    ]

    spacing: 22

    // Only tell how the keys of the editor are called.
    Shortcut { id: turnLeftKey; enabled: false; sequence: "Shift+R" }
    Shortcut { id: turnRightKey; enabled: false; sequence: "R" }
    Shortcut { id: mirrorKey; enabled: false; sequence: "M" }

    component Heading: Label {
        color: Theme.secondaryText
        font.pixelSize: 12
        font.weight: Font.DemiBold
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 0.6
    }

    component Choice: IconButton {
        property bool chosen: false
        implicitHeight: 36
        fill: chosen ? Theme.accent : Theme.control
        hoverFill: chosen ? Qt.lighter(Theme.accent, 1.15) : Theme.controlHover
        Accessible.role: Accessible.RadioButton
        Accessible.checkable: true
        Accessible.checked: chosen
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 8

        IconButton {
            objectName: "turnLeft"
            Layout.fillWidth: true
            iconName: "turn-left"
            fill: Theme.control
            tip: qsTr("Turn left (%1)").arg(turnLeftKey.nativeText)
            onClicked: root.editor.turn(3)
        }
        IconButton {
            objectName: "turnRight"
            Layout.fillWidth: true
            iconName: "turn-right"
            fill: Theme.control
            tip: qsTr("Turn right (%1)").arg(turnRightKey.nativeText)
            onClicked: root.editor.turn(1)
        }
        IconButton {
            objectName: "mirror"
            Layout.fillWidth: true
            iconName: "mirror"
            fill: Theme.control
            tip: qsTr("Mirror (%1)").arg(mirrorKey.nativeText)
            onClicked: root.editor.mirror()
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        spacing: 6

        RowLayout {
            Layout.fillWidth: true

            Heading {
                Layout.fillWidth: true
                text: qsTr("Straighten")
            }
            SpinBox {
                id: degrees
                objectName: "degrees"
                // In tenths of a degree, as it takes whole numbers only.
                from: -450
                to: 450
                editable: true
                Layout.preferredWidth: 128
                font.pixelSize: 14
                value: Math.round(root.editor.straightened * 10)
                textFromValue: (value, locale) => qsTr("%1°").arg(Number(value / 10).toLocaleString(locale, "f", 1))
                valueFromText: (text, locale) => {
                    try {
                        return Math.round(Number.fromLocaleString(locale, text.replace(/[°\s]/g, "").replace(/[.,]/, locale.decimalPoint)) * 10)
                    } catch (error) {
                        return Math.round(root.editor.straightened * 10)
                    }
                }
                validator: RegularExpressionValidator { regularExpression: /[-+−]?\d{0,2}([.,]\d?)?\s?°?/ }
                Accessible.name: qsTr("Straighten")
                onValueModified: {
                    root.editor.straighten(value / 10)
                    root.editor.settle()
                    // The photo may be too small for that much; and changing it replaced the binding.
                    value = Qt.binding(() => Math.round(root.editor.straightened * 10))
                }

                Connections {
                    target: degrees.contentItem as TextInput
                    // The keys belong to the editor again.
                    function onAccepted() {
                        degrees.focus = false
                    }
                }
            }
        }
        AppSlider {
            id: slider
            objectName: "straighten"
            Layout.fillWidth: true
            from: -45
            to: 45
            stepSize: 0.1
            filled: false
            value: root.editor.straightened
            Accessible.name: qsTr("Straighten")
            onMoved: {
                root.editor.straighten(value)
                value = Qt.binding(() => root.editor.straightened)
                if (!pressed)
                    root.editor.settle()
            }
            onPressedChanged: if (!pressed) root.editor.settle()
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        spacing: 8

        Heading { text: qsTr("Ratio") }
        Flow {
            Layout.fillWidth: true
            spacing: 6

            Repeater {
                model: root.ratios

                Choice {
                    required property var modelData
                    objectName: "ratio" + modelData.value
                    text: modelData.label
                    chosen: root.editor.ratio === modelData.value
                    // The photo may be too small to be cut to it, which changes with the photo turned and straightened.
                    enabled: chosen || (root.editor.crop.width > 0 && root.editor.takesRatio(modelData.value))
                    onClicked: root.editor.setRatio(modelData.value)
                }
            }
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        spacing: 8

        Heading { text: qsTr("Orientation") }
        RowLayout {
            spacing: 6

            Repeater {
                model: [{ value: false, label: qsTr("Across"), icon: "across" }, { value: true, label: qsTr("Upright"), icon: "upright" }]

                Choice {
                    required property var modelData
                    objectName: modelData.icon
                    iconName: modelData.icon
                    text: modelData.label
                    enabled: root.editor.hasOrientation
                    chosen: enabled && root.editor.upright === modelData.value
                    onClicked: root.editor.setUpright(modelData.value)
                }
            }
        }
    }
}
