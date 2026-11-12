.class public Lbl/GenSub;
.super Lbl/GenBase;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<S:",
        "Ljava/lang/Object;",
        ">",
        "Lbl/GenBase<",
        "TS;",
        ">;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lbl/GenBase;-><init>()V
    return-void
.end method

.method public id(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TS;)TS;"
        }
    .end annotation
    const/4 v0, 0x0
    return-object v0
.end method

# kotlinc's $suspendImpl shape: a generic static method taking the instance first, whose type
# variable stands for the class's own.
.method public static callId(Lbl/GenSub;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<S:",
            "Ljava/lang/Object;",
            ">(",
            "Lbl/GenSub<",
            "TS;",
            ">;TS;)TS;"
        }
    .end annotation
    invoke-super {p0, p1}, Lbl/GenBase;->id(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method
