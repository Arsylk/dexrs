.class Lfx/java/naming/ab;
.super Lfx/java/naming/Worker;
.source "SourceFile"


# instance fields
.field final size:I


# direct methods
.method public constructor <init>(I)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "size"
        }
    .end annotation

    .line 176
    invoke-direct {p0}, Lfx/java/naming/Worker;-><init>()V

    .line 177
    iput p1, p0, Lfx/java/naming/ab;->size:I

    return-void
.end method


# virtual methods
.method public toString()Ljava/lang/String;
    .registers 4

    .line 182
    iget v0, p0, Lfx/java/naming/ab;->size:I

    iget p0, p0, Lfx/java/naming/Worker;->done:I

    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "ab"

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
