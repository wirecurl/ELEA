#include "typeface.h"

#include <QFont>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QList>

#include <array>

using namespace Qt::StringLiterals;

bool useTypeface(const QString &directory)
{
    // The weights and styles the views use.
    static constexpr std::array faces{"Regular", "Italic", "Medium", "SemiBold", "Bold", "ExtraBold"};
    QList<int> loaded;
    for (const char *face : faces) {
        const QString file = u"%1/FiraSans-%2.ttf"_s.arg(directory, QLatin1StringView(face));
        const int id = QFontDatabase::addApplicationFont(file);
        if (id < 0) {
            qWarning("Could not load the font %s; using the system font.", qPrintable(file));
            for (const int other : std::as_const(loaded))
                QFontDatabase::removeApplicationFont(other);
            return false;
        }
        loaded.append(id);
    }
    QFont font = QGuiApplication::font();
    font.setFamilies({QFontDatabase::applicationFontFamilies(loaded.first()).value(0)});
    QGuiApplication::setFont(font);
    return true;
}
