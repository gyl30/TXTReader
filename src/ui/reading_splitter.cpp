#include "reading_splitter.h"

reading_splitter::reading_splitter(QWidget* parent) : QSplitter(Qt::Horizontal, parent)
{
    setObjectName("readingSplitter");
    setHandleWidth(4);
    setChildrenCollapsible(false);
}
