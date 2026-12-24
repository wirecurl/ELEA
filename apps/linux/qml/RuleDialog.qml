import QtQuick
import Elea

// Adds or changes a rule by which new photos go into the shared library on their own.
AppDialog {
    id: root

    required property Household household
    // The rule to change; past the last one it is a new one.
    property int index: 0
    // The day to share from as an ISO date, or empty.
    readonly property string start: since.checked ? day.isoDate : ""

    // `rule` as Household.rules holds it, or null for a new one.
    function edit(index: int, rule: var) {
        root.index = index
        camera.checked = rule !== null && rule.cameraOnly
        const start = rule !== null ? rule.start : ""
        always.checked = start === ""
        since.checked = start !== ""
        day.chooseIso(start !== "" ? start : Qt.formatDate(new Date(), Qt.ISODate))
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

        AppRadioButton {
            id: always
            text: qsTr("Whenever they were taken")
        }
        AppRadioButton {
            id: since
            text: qsTr("Taken from a day on")
        }
        DayPicker {
            id: day
            objectName: "day"
            leftPadding: since.indicator.width + since.spacing
            bottomPadding: 6
            visible: since.checked
        }
        AppSwitch {
            id: camera
            objectName: "camera"
            text: qsTr("Only camera photos")
        }
    }
}
