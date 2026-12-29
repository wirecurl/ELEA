pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Elea

// The colour of a photo.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    // Whether the next click on the photo says what is grey.
    required property bool picking
    // Whether a drag over the photo changes the ranges of what it begins on, and which part of them.
    required property bool aiming
    property int part: PhotoEditor.ColourPart.Saturation
    // In the order of EditAmount.index, with where they lie on the colour wheel.
    readonly property var ranges: [
        { value: 0, label: qsTr("Red"), degrees: 0 },
        { value: 1, label: qsTr("Orange"), degrees: 30 },
        { value: 2, label: qsTr("Yellow"), degrees: 60 },
        { value: 3, label: qsTr("Green"), degrees: 120 },
        { value: 4, label: qsTr("Aqua"), degrees: 180 },
        { value: 5, label: qsTr("Blue"), degrees: 240 },
        { value: 6, label: qsTr("Purple"), degrees: 270 },
        { value: 7, label: qsTr("Magenta"), degrees: 300 }
    ]
    readonly property var tones: [
        { value: 0, label: qsTr("Shadows") },
        { value: 1, label: qsTr("Midtones") },
        { value: 2, label: qsTr("Highlights") },
        { value: 3, label: qsTr("Overall") }
    ]
    readonly property var parts: [
        { value: PhotoEditor.ColourPart.Hue, label: qsTr("Hue") },
        { value: PhotoEditor.ColourPart.Saturation, label: qsTr("Saturation") },
        { value: PhotoEditor.ColourPart.Luminance, label: qsTr("Luminance") }
    ]
    property int range: 0
    property int tone: 0
    readonly property real degrees: root.ranges[root.range].degrees
    readonly property color dark: Qt.rgba(0.08, 0.08, 0.08, 1)
    readonly property color light: Qt.rgba(0.94, 0.94, 0.94, 1)

    function neighbour(offset: int): real {
        return root.ranges[(root.range + offset + root.ranges.length) % root.ranges.length].degrees
    }

    signal pickingToggled()
    signal aimingToggled()

    spacing: 6

    // Only tells how the key of the editor is called.
    Shortcut { id: whiteKey; enabled: false; sequence: "W" }

    AmountSlider {
        objectName: "amount" + setting
        Layout.fillWidth: true
        editor: root.editor
        setting: EditAmount.Setting.Temperature
        label: qsTr("Temperature")
        track: Theme.temperatures
        beside: IconButton {
            objectName: "pickWhite"
            implicitHeight: 32
            leftPadding: 7
            rightPadding: 7
            iconName: "pipette"
            tip: qsTr("Take the white balance from the photo (%1)").arg(whiteKey.nativeText)
            fill: root.picking ? Theme.accent : "transparent"
            Accessible.checkable: true
            Accessible.checked: root.picking
            onClicked: root.pickingToggled()
        }
    }
    AmountSlider {
        objectName: "amount" + setting
        Layout.fillWidth: true
        editor: root.editor
        setting: EditAmount.Setting.Tint
        label: qsTr("Tint")
        track: Theme.tints
    }
    AmountSlider {
        objectName: "amount" + setting
        Layout.fillWidth: true
        editor: root.editor
        setting: EditAmount.Setting.Vibrance
        label: qsTr("Vibrance")
    }
    AmountSlider {
        objectName: "amount" + setting
        Layout.fillWidth: true
        editor: root.editor
        setting: EditAmount.Setting.Saturation
        label: qsTr("Saturation")
    }

    EditSection {
        objectName: "ranges"
        Layout.fillWidth: true
        Layout.topMargin: 8
        name: qsTr("Colour ranges")
        changed: root.editor.ranged
        onReset: root.editor.resetSection(PhotoEditor.Section.Ranges)
        beside: IconButton {
            objectName: "aim"
            iconName: "move-vertical"
            tip: qsTr("Change a colour in the photo")
            fill: root.aiming ? Theme.accent : "transparent"
            Accessible.checkable: true
            Accessible.checked: root.aiming
            onClicked: root.aimingToggled()
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: 0

            Repeater {
                model: root.ranges

                Choice {
                    id: swatch
                    required property var modelData
                    objectName: "range" + modelData.value
                    Layout.fillWidth: true
                    padding: 0
                    tip: modelData.label
                    chosen: root.range === modelData.value
                    outlined: false
                    fill: chosen ? Qt.rgba(1, 1, 1, 0.2) : "transparent"
                    hoverFill: Theme.controlHover
                    onClicked: root.range = modelData.value

                    contentItem: Item {
                        Rectangle {
                            anchors.centerIn: parent
                            width: 20
                            height: 20
                            radius: 10
                            color: Theme.wheel(swatch.modelData.degrees, 0.85)
                            border.width: 1
                            border.color: Theme.surfaceBorder
                        }
                    }
                }
            }
        }
        // What a drag over the photo changes.
        Flow {
            Layout.fillWidth: true
            visible: root.aiming
            spacing: 6

            Repeater {
                model: root.parts

                Choice {
                    required property var modelData
                    objectName: "part" + modelData.value
                    text: modelData.label
                    chosen: root.part === modelData.value
                    onClicked: root.part = modelData.value
                }
            }
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.RangeHue
            index: root.range
            label: qsTr("Hue")
            track: [Theme.wheel(root.neighbour(-1), 0.8), Theme.wheel(root.degrees, 0.8), Theme.wheel(root.neighbour(1), 0.8)]
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.RangeSaturation
            index: root.range
            label: qsTr("Saturation")
            track: [Theme.wheel(root.degrees, 0), Theme.wheel(root.degrees, 0.9)]
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.RangeLuminance
            index: root.range
            label: qsTr("Luminance")
            track: [root.dark, Theme.wheel(root.degrees, 0.8), root.light]
        }
    }

    EditSection {
        objectName: "grading"
        Layout.fillWidth: true
        name: qsTr("Colour grading")
        changed: root.editor.graded
        onReset: root.editor.resetSection(PhotoEditor.Section.Grading)

        Flow {
            Layout.fillWidth: true
            spacing: 6

            Repeater {
                model: root.tones

                Choice {
                    required property var modelData
                    objectName: "tone" + modelData.value
                    text: modelData.label
                    chosen: root.tone === modelData.value
                    onClicked: root.tone = modelData.value
                }
            }
        }
        EditAmount {
            id: toneHue
            editor: root.editor
            setting: EditAmount.Setting.ToneHue
            index: root.tone
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.ToneHue
            index: root.tone
            label: qsTr("Hue")
            track: [0, 60, 120, 180, 240, 300, 360].map(degrees => Theme.wheel(degrees, 0.8))
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.ToneSaturation
            index: root.tone
            label: qsTr("Saturation")
            track: [Theme.wheel(toneHue.value, 0), Theme.wheel(toneHue.value, 0.9)]
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.ToneLuminance
            index: root.tone
            label: qsTr("Luminance")
            track: [root.dark, root.light]
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.Balance
            label: qsTr("Balance")
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.Blending
            label: qsTr("Blending")
        }
    }
}
