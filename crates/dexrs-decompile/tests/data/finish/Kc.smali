# A static initialiser that stores the result of a method declaring IOException: neither the
# static block nor a field initialiser may raise it.
.class public Lt/Kc;
.super Ljava/lang/Object;

.field public static final S:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 1
    invoke-static {}, Lt/Kc;->load()Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lt/Kc;->S:Ljava/lang/String;
    return-void
.end method

.method public static load()Ljava/lang/String;
    .registers 1
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation
    new-instance v0, Ljava/io/IOException;
    invoke-direct {v0}, Ljava/io/IOException;-><init>()V
    throw v0
.end method
