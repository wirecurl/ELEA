import QtQuick
import Elea

// A number of the light and colour, or of what a mask adds to it.
ValueSlider {
    id: root

    required property PhotoEditor editor
    required property int setting
    property int index: 0
    // Of the photo itself unless it is one of its masks.
    property int mask: -1

    value: amount.value
    least: amount.least
    greatest: amount.greatest
    neutral: amount.neutral
    onMoved: value => amount.set(value)
    onSettled: root.editor.settle()

    // Another mask may be in the place of the one it changed.
    Connections {
        target: root.editor
        enabled: root.mask >= 0
        function onLeapt() { root.letGo() }
    }
    EditAmount {
        id: amount
        editor: root.editor
        setting: root.setting
        index: root.index
        mask: root.mask
    }
}
