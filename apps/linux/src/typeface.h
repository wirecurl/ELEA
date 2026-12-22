#pragma once

#include <QString>

// Makes Fira Sans from `directory` the application font. Unless every face loads, the system font stays and it
// returns false.
bool useTypeface(const QString &directory);
