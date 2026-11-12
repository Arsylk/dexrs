.class public Lln/Sub;
.super Lln/Base;

.field public count:I

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Lln/Base;-><init>()V
    const/4 v0, 0x2
    iput v0, p0, Lln/Sub;->count:I
    return-void
.end method

# Not an override of Base.go: another name and parameter type.
.method public run(Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    const-string v0, "sub"
    return-object v0
.end method
