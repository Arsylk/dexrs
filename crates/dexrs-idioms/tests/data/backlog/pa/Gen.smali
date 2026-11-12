.class public Lpa/Gen;
.super Lpa/Base;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T:",
        "Ljava/lang/Object;",
        ">",
        "Lpa/Base;"
    }
.end annotation

# A this-free prologue computing the one argument of super(..): a dexrs$arg helper.
.method public constructor <init>(Ljava/lang/Object;)V
    .registers 3
    invoke-static {p1}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    invoke-virtual {v0, v0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    invoke-direct {p0, v0}, Lpa/Base;-><init>(Ljava/lang/String;)V
    return-void
.end method
