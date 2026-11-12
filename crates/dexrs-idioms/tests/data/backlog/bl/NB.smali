.class public Lbl/NB;
.super Ljava/lang/Object;

.field public tag:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lbl/NB;->tag:Ljava/lang/String;
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1}, Lbl/NB;-><init>(Ljava/lang/String;)V
    return-void
.end method
