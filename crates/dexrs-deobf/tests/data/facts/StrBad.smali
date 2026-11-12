.class public final Lf/StrBad;
.super Lf/Base3;

.field final k:Ljava/lang/String;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Lf/Base3;-><init>()V
    const-string v0, "K"
    iput-object v0, p0, Lf/StrBad;->k:Ljava/lang/String;
    return-void
.end method
