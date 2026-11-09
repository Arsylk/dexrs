.class public final Lr8/Fail;
.super Ljava/lang/RuntimeException;

# A store before RuntimeException(String), which the table leaves out: Throwable's
# constructor calls fillInStackTrace() on this, which a subclass may override, and Fail
# overrides getMessage().

.field public final code:I

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    iput p2, p0, Lr8/Fail;->code:I
    invoke-direct {p0, p1}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;)V
    return-void
.end method

.method public final getMessage()Ljava/lang/String;
    .registers 2
    const-string v0, "fail"
    return-object v0
.end method
