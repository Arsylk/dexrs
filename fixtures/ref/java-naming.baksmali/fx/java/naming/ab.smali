.class Lfx/java/naming/ab;
.super Lfx/java/naming/Worker;
.source "Locals.java"


# instance fields
.field final size:I


# direct methods
.method constructor <init>(I)V
    .registers 2
    .param p1, "size"    # I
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

    .line 178
    return-void
.end method


# virtual methods
.method public toString()Ljava/lang/String;
    .registers 5

    .line 182
    iget v0, p0, Lfx/java/naming/ab;->size:I

    iget v1, p0, Lfx/java/naming/ab;->done:I

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "ab"

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
