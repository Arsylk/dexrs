# this escapes to see() before the store (DEOBF 4.7).
.class public final Lf/StrEsc;
.super Ljava/lang/Object;

.field final e:Ljava/lang/String;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    invoke-static {p0}, Lf/StrEsc;->see(Lf/StrEsc;)V
    const-string v0, "E"
    iput-object v0, p0, Lf/StrEsc;->e:Ljava/lang/String;
    return-void
.end method

.method static see(Lf/StrEsc;)V
    .registers 1
    return-void
.end method
