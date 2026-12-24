pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Elea

// The colour of a photo.
ColumnLayout {
    id: root

    required property PhotoEditor editor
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
    property int range: 0
    property int tone: 0
    readonly property real degrees: root.ranges[root.range].degrees
    readonly property color dark: Qt.rgba(0.08, 0.08, 0.08, 1)
    readonly property color light: Qt.rgba(0.94, 0.94, 0.94, 1)

    // A colour of the wheel, mixed with grey as `part` says.
    function wheel(degrees: real, part: real): color {
        const pure = Qt.hsva(((degrees % 360) + 360) % 360 / 360, 1, 1, 1)
        const mixed = channel => 0.55 + (channel - 0.55) * part
        return Qt.rgba(mixed(pure.r), mixed(pure.g), mixed(pure.b), 1)
    }

    function neighbour(offset: int): real {
        return root.ranges[(root.range + offset + root.ranges.length) % root.ranges.length].degrees
    }

    spacing: 6

    AmountSlider {
        objectName: "amount" + setting
        Layout.fillWidth: true
        editor: root.editor
        setting: EditAmount.Setting.Temperature
        label: qsTr("Temperature")
        track: [root.wheel(215, 0.7), root.wheel(0, 0), root.wheel(45, 0.8)]
    }
    AmountSlider {
        objectName: "amount" + setting
        Layout.fillWidth: true
        editor: root.editor
        setting: EditAmount.Setting.Tint
        label: qsTr("Tint")
        track: [root.wheel(120, 0.6), root.wheel(0, 0), root.wheel(300, 0.6)]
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
                            color: root.wheel(swatch.modelData.degrees, 0.85)
                            border.width: 1
                            border.color: Theme.surfaceBorder
                        }
                    }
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
            track: [root.wheel(root.neighbour(-1), 0.8), root.wheel(root.degrees, 0.8), root.wheel(root.neighbour(1), 0.8)]
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.RangeSaturation
            index: root.range
            label: qsTr("Saturation")
            track: [root.wheel(root.degrees, 0), root.wheel(root.degrees, 0.9)]
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.RangeLuminance
            index: root.range
            label: qsTr("Luminance")
            track: [root.dark, root.wheel(root.degrees, 0.8), root.light]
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
            track: [0, 60, 120, 180, 240, 300, 360].map(degrees => root.wheel(degrees, 0.8))
        }
        AmountSlider {
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: EditAmount.Setting.ToneSaturation
            index: root.tone
            label: qsTr("Saturation")
            track: [root.wheel(toneHue.value, 0), root.wheel(toneHue.value, 0.9)]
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
