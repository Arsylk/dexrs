.class public Ltn/Zf;
.super Ljava/util/zip/ZipFile;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation
    invoke-direct {p0, p1}, Ljava/util/zip/ZipFile;-><init>(Ljava/lang/String;)V
    return-void
.end method

# R8 proved it never called; every ZipFile constructor declares IOException.
.method private constructor <init>(I)V
    .registers 3
    const/4 v0, 0x0
    throw v0
.end method
