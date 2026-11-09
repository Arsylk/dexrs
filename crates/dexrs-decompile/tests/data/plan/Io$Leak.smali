# See Io.smali.
.class public final Lt/Io$Leak;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lt/Io;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "Leak"
.end annotation

.field final synthetic b:Lt/Io;

.method public constructor <init>(Lt/Io;)V
    .registers 2
    iput-object p1, p0, Lt/Io$Leak;->b:Lt/Io;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
