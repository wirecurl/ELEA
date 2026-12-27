pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The criteria of a smart album, the usual ones first and the rest on demand unless one of them is set.
Column {
    id: root

    required property SmartAlbumForm form

    readonly property bool setsMore: root.form.stars > 0 || root.form.unrated || root.form.unreadable.includes("rating")
                                     || ["keywords", "cameras", "contributors", "albums", "withoutPeople", "withoutPlaces"]
        .some(list => root.form.chosen[list].length > 0 || root.form.unreadable.includes(list))
    property bool showsMore: false
    onSetsMoreChanged: if (root.setsMore) root.showsMore = true

    function choose(row: ListRow) {
        choices.list = row.list
        choices.title = row.title
        choices.about = row.about
        choices.findText = row.findText
        choices.noneFoundText = row.noneFoundText
        choices.noneText = row.noneText
        choices.open()
    }

    spacing: 18

    component Caption: AppLabel {
        color: Theme.secondaryText
        font.pixelSize: 13
        font.weight: Font.DemiBold
    }

    component Hint: AppLabel {
        width: parent ? parent.width : 0
        visible: text !== ""
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 13
    }

    // A criterion that is chosen in place, or what stands for one this version cannot read.
    component Section: Column {
        id: section
        required property string title
        // As in SmartAlbumForm.unreadable.
        required property string criterion
        readonly property bool readable: !root.form.unreadable.includes(section.criterion)
        default property alias controls: inside.data

        width: root.width
        spacing: 8

        Caption { text: section.title }
        Column {
            id: inside
            width: parent.width
            visible: section.readable
            spacing: 8
        }
        Hint {
            visible: !section.readable
            text: root.unreadableText
        }
    }

    readonly property string unreadableText: qsTr("Set to something this version of the app doesn’t know. It stays as it is.")

    // A criterion that names several of many, chosen in a dialog.
    component ListRow: IconButton {
        id: row
        required property string list
        required property string title
        // What holds while nothing is chosen.
        required property string anyText
        property string about: qsTr("What matches any of them counts.")
        required property string findText
        required property string noneFoundText
        required property string noneText
        readonly property bool readable: !root.form.unreadable.includes(row.list)
        readonly property string summary: row.readable ? root.form.summaries[row.list] || row.anyText : root.unreadableText

        objectName: row.list
        width: root.width
        height: texts.implicitHeight + 20
        enabled: row.readable
        text: row.title + ": " + row.summary
        onClicked: root.choose(row)

        contentItem: Item {
            Column {
                id: texts
                anchors.left: parent.left
                anchors.right: chevron.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                AppLabel {
                    width: parent.width
                    text: row.title
                    elide: Text.ElideRight
                    color: Theme.text
                    font.pixelSize: 14
                    font.weight: Font.Medium
                }
                AppLabel {
                    width: parent.width
                    text: row.summary
                    wrapMode: Text.Wrap
                    maximumLineCount: 3
                    elide: Text.ElideRight
                    color: root.form.chosen[row.list].length > 0 ? Theme.accent : Theme.secondaryText
                    font.pixelSize: 13
                }
            }
            Image {
                id: chevron
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: row.readable
                sourceSize: Qt.size(16, 16)
                source: Theme.icon("next")
                opacity: 0.55
            }
        }
        background: Rectangle {
            radius: 14
            color: row.down ? Theme.controlPressed : row.hovered ? Theme.controlHover : Theme.control
            border.width: row.visualFocus ? 2 : 0
            border.color: Theme.accent
        }
    }

    component PeopleRow: ListRow {
        about: qsTr("People with a name.")
        findText: qsTr("Find a person")
        noneFoundText: qsTr("Nobody with this name")
        noneText: qsTr("Nobody has a name yet. Name people in the library to choose them here.")
    }

    component PlacesRow: ListRow {
        findText: qsTr("Find a place")
        noneFoundText: qsTr("No place found")
        noneText: qsTr("No photo in your library has a place yet.")
    }

    // One end of a period, which may stay open.
    component DayRow: Row {
        id: end
        required property string label
        required property string day
        required property string dayText
        required property string pickText
        required property string clearText
        signal chosen(string day)

        spacing: 6

        DayField {
            id: field
            width: root.width - (clear.visible ? clear.width + end.spacing : 0)
            label: end.label
            day: end.day
            text: end.day !== "" ? end.label + ": " + end.dayText : end.pickText
            Accessible.name: field.text
            onChosen: day => end.chosen(day)
        }
        IconButton {
            id: clear
            visible: end.day !== ""
            iconName: "close"
            tip: end.clearText
            onClicked: end.chosen("")
        }
    }

    CriteriaChoicesDialog {
        id: choices
        form: root.form
    }

    Column {
        width: parent.width
        spacing: 6

        PeopleRow {
            list: "people"
            title: qsTr("People")
            anyText: qsTr("Anybody or nobody")
        }
        PlacesRow {
            list: "places"
            title: qsTr("Places")
            anyText: qsTr("Anywhere")
        }
    }

    Column {
        width: parent.width
        visible: root.form.chosen.people.length > 1 && !root.form.unreadable.includes("people")
        spacing: 8

        Caption { text: qsTr("How many of these people a photo shows") }
        SegmentedControl {
            options: [
                { value: 0, label: qsTr("All of them") },
                { value: 1, label: qsTr("Any of them") }
            ]
            current: root.form.anyPerson ? 1 : 0
            onChosen: value => root.form.anyPerson = value === 1
        }
    }

    Section {
        criterion: "time"
        title: qsTr("Taken")

        AppComboBox {
            id: time
            objectName: "time"
            width: parent.width
            textRole: "label"
            valueRole: "value"
            model: [
                { value: SmartAlbumForm.Time.Any, label: qsTr("At any time") },
                { value: SmartAlbumForm.Time.Year, label: qsTr("In a year") },
                { value: SmartAlbumForm.Time.Dates, label: qsTr("In a period") },
                { value: SmartAlbumForm.Time.Last, label: qsTr("In the last …") }
            ]
            currentIndex: model.findIndex(choice => choice.value === root.form.time)
            Accessible.name: qsTr("Taken")
            onActivated: {
                root.form.time = currentValue
                // Choosing replaced the binding.
                currentIndex = Qt.binding(() => model.findIndex(choice => choice.value === root.form.time))
            }
        }
        AppSpinBox {
            objectName: "year"
            width: 160
            visible: root.form.time === SmartAlbumForm.Time.Year
            // The years the server takes.
            from: 1800
            to: 9998
            value: root.form.year
            // A year has no thousands separator.
            textFromValue: value => String(value)
            valueFromText: text => parseInt(text, 10)
            Accessible.name: qsTr("Year")
            onValueModified: root.form.year = value
            onTyped: value => root.form.year = value
        }
        DayRow {
            objectName: "firstDay"
            visible: root.form.time === SmartAlbumForm.Time.Dates
            label: qsTr("From")
            day: root.form.firstDay
            dayText: root.form.firstDayText
            pickText: qsTr("Choose the first day")
            clearText: qsTr("Remove the first day")
            onChosen: day => root.form.firstDay = day
        }
        DayRow {
            objectName: "lastDay"
            visible: root.form.time === SmartAlbumForm.Time.Dates
            label: qsTr("To")
            day: root.form.lastDay
            dayText: root.form.lastDayText
            pickText: qsTr("Choose the last day")
            clearText: qsTr("Remove the last day")
            onChosen: day => root.form.lastDay = day
        }
        Row {
            visible: root.form.time === SmartAlbumForm.Time.Last
            spacing: 12

            AppSpinBox {
                objectName: "count"
                anchors.verticalCenter: parent.verticalCenter
                width: 140
                from: 1
                // As many as the server takes.
                to: 1000
                value: root.form.count
                Accessible.name: qsTr("How many")
                onValueModified: root.form.count = value
                onTyped: value => root.form.count = value
            }
            SegmentedControl {
                options: [
                    { value: 0, label: qsTr("Days") },
                    { value: 1, label: qsTr("Months") }
                ]
                current: root.form.inMonths ? 1 : 0
                onChosen: value => root.form.inMonths = value === 1
            }
        }
        Hint {
            readonly property bool wrong: root.form.timeProblem === SmartAlbumForm.TimeProblem.Order
            text: wrong ? qsTr("The last day is before the first.")
                  : root.form.timeProblem === SmartAlbumForm.TimeProblem.NoDay ? qsTr("Choose the first or the last day.") : ""
            color: wrong ? Theme.danger : Theme.secondaryText
        }
    }

    Section {
        criterion: "kind"
        title: qsTr("Photos or videos")

        SegmentedControl {
            options: [
                { value: SmartAlbumForm.Kind.Any, label: qsTr("Everything") },
                { value: SmartAlbumForm.Kind.Photos, label: qsTr("Photos") },
                { value: SmartAlbumForm.Kind.Videos, label: qsTr("Videos") }
            ]
            current: root.form.kind
            onChosen: value => root.form.kind = value
        }
    }

    Column {
        width: parent.width
        spacing: 4

        AppSwitch {
            objectName: "favourites"
            text: qsTr("Only favorites")
            enabled: !root.form.unreadable.includes("favourites")
            checked: root.form.favourites
            onToggled: root.form.favourites = checked
        }
        Hint {
            visible: root.form.unreadable.includes("favourites")
            text: root.unreadableText
        }
    }

    Section {
        criterion: "collection"
        title: qsTr("Collection")
        // A server that does not know them refuses the album.
        visible: Library.collectionsState === Library.Collections.Known || root.form.collection !== "" || !readable

        AppComboBox {
            objectName: "collection"
            width: parent.width
            textRole: "label"
            valueRole: "value"
            // One chosen elsewhere stays, whatever this server has told so far.
            readonly property bool recognised: Library.recognises
                                               || Library.collectionChoices.some(choice => choice.recognised && choice.value === root.form.collection)
            model: [{ value: "", label: qsTr("Any collection") },
                    ...Library.collectionChoices.filter(choice => !choice.recognised || recognised)]
            currentIndex: model.findIndex(choice => choice.value === root.form.collection)
            Accessible.name: qsTr("Collection")
            onActivated: {
                root.form.collection = currentValue
                // As for the time.
                currentIndex = Qt.binding(() => model.findIndex(choice => choice.value === root.form.collection))
            }
        }
    }

    Section {
        criterion: "scope"
        title: qsTr("Library")
        visible: Library.hasSharedLibrary || root.form.scope !== SmartAlbumForm.Scope.All || !readable

        SegmentedControl {
            options: [
                { value: SmartAlbumForm.Scope.All, label: qsTr("Both") },
                { value: SmartAlbumForm.Scope.Personal, label: qsTr("Personal") },
                { value: SmartAlbumForm.Scope.Shared, label: qsTr("Shared") }
            ]
            current: root.form.scope
            onChosen: value => root.form.scope = value
        }
    }

    IconButton {
        objectName: "moreCriteria"
        visible: !root.showsMore
        iconName: "plus"
        text: qsTr("More criteria")
        fill: Theme.control
        onClicked: root.showsMore = true
    }
    Section {
        criterion: "rating"
        title: qsTr("At least so many stars")
        // As for the collection.
        visible: root.showsMore && (Library.tellsLabels || root.form.stars > 0 || root.form.unrated || !readable)

        StarsFilter {
            stars: root.form.stars
            unrated: root.form.unrated
            offersUnrated: Library.filtersLabels
            onChosen: (stars, unrated) => {
                root.form.unrated = unrated
                root.form.stars = stars
            }
        }
    }
    ListRow {
        list: "keywords"
        visible: root.showsMore && (Library.tellsLabels || root.form.chosen.keywords.length > 0 || !readable)
        title: qsTr("Keywords")
        anyText: qsTr("Any or none")
        about: qsTr("Keywords of photos in your library.")
        findText: qsTr("Find a keyword")
        noneFoundText: qsTr("No keyword found")
        noneText: qsTr("No photo in your library has a keyword yet.")
    }
    KeywordsMatch {
        visible: root.showsMore && root.form.chosen.keywords.length > 1 && (Library.filtersLabels || root.form.allKeywords)
        all: root.form.allKeywords
        onChosen: all => root.form.allKeywords = all
    }
    Column {
        width: parent.width
        visible: root.showsMore
        spacing: 6

        ListRow {
            list: "cameras"
            title: qsTr("Cameras")
            anyText: qsTr("Any camera")
            findText: qsTr("Find a camera")
            noneFoundText: qsTr("No camera found")
            noneText: qsTr("No photo in your library names its camera yet.")
        }
        ListRow {
            list: "contributors"
            title: qsTr("Added to the library by")
            anyText: qsTr("Anybody")
            findText: qsTr("Find a person")
            noneFoundText: qsTr("Nobody with this name")
            noneText: ""
        }
        ListRow {
            list: "albums"
            title: qsTr("In one of these albums")
            anyText: qsTr("In any or none")
            findText: qsTr("Find an album")
            noneFoundText: qsTr("No album found")
            noneText: qsTr("There is no album to choose. Smart albums can’t be chosen.")
        }
        PeopleRow {
            list: "withoutPeople"
            title: qsTr("Without these people")
            anyText: qsTr("Leave nobody out")
        }
        PlacesRow {
            list: "withoutPlaces"
            title: qsTr("Not at these places")
            about: ""
            anyText: qsTr("Leave no place out")
        }
        Hint {
            topPadding: 4
            text: qsTr("Only what is known counts: photos with a face nobody recognised or without a place stay in. An album that leaves something out can’t be shared.")
        }
    }
}
