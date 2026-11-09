# See Io.smali.
.class public final Lt/Io$In;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lt/Io;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "In"
.end annotation

.field final synthetic b:Lt/Io;

.method public constructor <init>(Lt/Io;)V
    .registers 2
    iput-object p1, p0, Lt/Io$In;->b:Lt/Io;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public outer()Lt/Io;
    .registers 2
    iget-object v0, p0, Lt/Io$In;->b:Lt/Io;
    return-object v0
.end method
