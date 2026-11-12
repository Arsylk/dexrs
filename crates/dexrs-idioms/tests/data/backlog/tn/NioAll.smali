.class public Ltn/NioAll;
.super Ljava/lang/Object;

# The one constructor declares a checked exception (its body raises it).
.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    if-nez p1, :ok
    new-instance v0, Ljava/io/IOException;
    invoke-direct {v0}, Ljava/io/IOException;-><init>()V
    throw v0
    :ok
    return-void
.end method
