import QtQuick
import QtQuick.Controls.Basic
import Elea

// Adds or changes a rule by which new photos go into the shared library on their own.
AppDialog {
    id: root

    required property Household household
    // The rule to change; past the last one it is a new one.
    property int index: 0
    // The day to share from as an ISO date, or empty.
    readonly property string start: {
        const pad = (number, digits) => String(number).padStart(digits, "0")
        return since.checked ? pad(day.year, 4) + "-" + pad(day.month + 1, 2) + "-" + pad(day.day, 2) : ""
    }

    // `rule` as Household.rules holds it, or null for a new one.
    function edit(index: int, rule: var) {
        root.index = index
        camera.checked = rule !== null && rule.cameraOnly
        const start = rule !== null && rule.start !== "" ? rule.start.split("-").map(Number) : null
        always.checked = start === null
        since.checked = start !== null
        const today = new Date()
        if (start !== null)
            day.choose(start[0], start[1] - 1, start[2])
        else
            day.choose(today.getFullYear(), today.getMonth(), today.getDate())
        open()
    }

    title: index < household.rules.length ? qsTr("Edit rule") : qsTr("Add rule")
    acceptText: qsTr("Save")
    onAccepted: household.setRule(index, start, camera.checked)

    // Changed from another client, the rule at the index may be another one.
    Connections {
        target: root.household
        enabled: root.visible
        function onRulesChanged() { root.reject() }
    }

    contentItem: Column {
        spacing: 6

        RadioButton {
            id: always
            leftPadding: 0
            font.pixelSize: 14
            text: qsTr("Whenever they were taken")
        }
        RadioButton {
            id: since
            leftPadding: 0
            font.pixelSize: 14
            text: qsTr("Taken from a day on")
        }
        DayPicker {
            id: day
            objectName: "day"
            leftPadding: 28
            bottomPadding: 6
            visible: since.checked
        }
        Switch {
            id: camera
            objectName: "camera"
            leftPadding: 0
            font.pixelSize: 14
            text: qsTr("Only camera photos")
        }
    }
}
