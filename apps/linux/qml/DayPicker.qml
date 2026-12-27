pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// A calendar to choose a day from, with the mouse or the arrow keys.
Column {
    id: root

    // The chosen day; the month counts from 0.
    property int year: 2000
    property int month: 0
    property int day: 1
    // The chosen day as an ISO date.
    readonly property string isoDate: {
        const pad = (number, digits) => String(number).padStart(digits, "0")
        return pad(root.year, 4) + "-" + pad(root.month + 1, 2) + "-" + pad(root.day, 2)
    }

    function chooseIso(date: string) {
        const [year, month, day] = date.split("-").map(Number)
        root.choose(year, month - 1, day)
    }

    // Moves the chosen day; a month without that day takes its last one.
    function choose(year: int, month: int, day: int) {
        const last = new Date(2000, 0, 1)
        // The constructor takes years below 100 for the 20th century.
        last.setFullYear(year, month + 1, 0)
        root.year = year
        root.month = month
        root.day = Math.min(day, last.getDate())
    }

    function shift(days: int) {
        const target = new Date(2000, 0, 1)
        target.setFullYear(year, month, day + days)
        if (target.getFullYear() >= years.from && target.getFullYear() <= years.to)
            choose(target.getFullYear(), target.getMonth(), target.getDate())
    }

    spacing: 8

    Row {
        spacing: 8

        AppComboBox {
            id: months
            width: 160
            textRole: "label"
            valueRole: "value"
            model: Array.from({ length: 12 }, (_, month) => ({ value: month, label: Qt.locale().standaloneMonthName(month) }))
            currentIndex: root.month
            Accessible.name: qsTr("Month")
            onActivated: {
                root.choose(root.year, currentValue, root.day)
                // Choosing replaced the binding.
                currentIndex = Qt.binding(() => root.month)
            }
        }

        AppSpinBox {
            id: years
            width: 140
            // The years the server takes.
            from: 1
            to: 9999
            value: root.year
            // A year has no thousands separator.
            textFromValue: value => String(value)
            valueFromText: text => parseInt(text, 10)
            Accessible.name: qsTr("Year")
            onValueModified: {
                root.choose(value, root.month, root.day)
                value = Qt.binding(() => root.year)
            }
            // The years on the way to it may lack the day.
            onTyped: year => {
                if (year >= 1000)
                    root.choose(year, root.month, root.day)
            }
        }
    }

    DayOfWeekRow {
        width: days.width
        padding: 0
        spacing: 0
        delegate: AppLabel {
            required property string shortName
            horizontalAlignment: Text.AlignHCenter
            text: shortName
            color: Theme.tertiaryText
            font.pixelSize: 12
        }
    }

    MonthGrid {
        id: days
        width: 308
        height: 216
        padding: 0
        spacing: 0
        year: root.year
        month: root.month
        activeFocusOnTab: true
        Accessible.name: new Date(root.year, root.month, root.day).toLocaleDateString(Qt.locale(), Locale.LongFormat)
        Keys.onLeftPressed: root.shift(-1)
        Keys.onRightPressed: root.shift(1)
        Keys.onUpPressed: root.shift(-7)
        Keys.onDownPressed: root.shift(7)

        delegate: AbstractButton {
            id: cell
            required property var model
            readonly property bool inMonth: model.month === root.month
            readonly property bool chosen: inMonth && model.day === root.day
            // The arrow keys move within the grid instead.
            focusPolicy: Qt.NoFocus
            hoverEnabled: true
            Accessible.name: model.day
            onClicked: root.choose(model.year, model.month, model.day)

            contentItem: AppLabel {
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                text: Qt.locale().toString(cell.model.day)
                color: cell.inMonth ? Theme.text : Theme.tertiaryText
                font.pixelSize: 14
                font.weight: cell.chosen ? Font.Bold : Font.Normal
            }
            background: Item {
                Rectangle {
                    anchors.centerIn: parent
                    width: 34
                    height: 34
                    radius: 17
                    color: cell.chosen ? Theme.accent : cell.hovered ? Theme.controlHover : "transparent"
                    border.width: cell.model.today && !cell.chosen || cell.chosen && days.activeFocus ? 1.5 : 0
                    border.color: cell.chosen ? Theme.text : Theme.accent
                }
            }
        }
    }
}
