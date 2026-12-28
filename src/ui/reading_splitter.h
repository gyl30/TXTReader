#pragma once

#include <QSplitter>

class reading_splitter final : public QSplitter
{
   public:
    explicit reading_splitter(QWidget* parent = nullptr);

   protected:
    QSplitterHandle* createHandle() override;
};
