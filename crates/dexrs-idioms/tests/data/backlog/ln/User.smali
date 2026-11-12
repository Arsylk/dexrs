.class public Lln/User;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# Base.a through a Sub-typed receiver.
.method public static read(Lln/Sub;)I
    .registers 2
    iget v0, p0, Lln/Base;->a:I
    return v0
.end method

# Base.go(Object) through a Sub-typed receiver, with a String argument.
.method public static call(Lln/Sub;)Ljava/lang/String;
    .registers 3
    const-string v0, "x"
    invoke-virtual {p0, v0}, Lln/Base;->go(Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
