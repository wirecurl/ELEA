import QtQuick
import Elea

// The field of a number in the editor.
AppSpinBox {
    id: root

    // How often the number shown goes into the whole one the field holds.
    property int parts: 1

    // What was typed with either decimal sign and either minus, `other` when it is no number.
    function read(text: string, locale: var, other: real): int {
        const plain = text.replace(/[°\s+]/g, "").replace("−", "-").replace(/[.,]/, locale.decimalPoint)
        try {
            return Math.round(Number.fromLocaleString(locale, plain) * root.parts)
        } catch (error) {
            return Math.round(other * root.parts)
        }
    }

    implicitHeight: 32
    font.pixelSize: 13
    inputMethodHints: Qt.ImhFormattedNumbersOnly

    // The keys belong to the editor again.
    Connections {
        target: root.contentItem as TextInput
        function onAccepted() { root.focus = false }
    }
}
