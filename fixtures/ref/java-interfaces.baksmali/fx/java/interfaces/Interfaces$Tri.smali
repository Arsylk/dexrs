.class public Lfx/java/interfaces/Interfaces$Tri;
.super Lfx/java/interfaces/Interfaces$Poly;
.source "Interfaces.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/interfaces/Interfaces;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Tri"
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 86
    invoke-direct {p0}, Lfx/java/interfaces/Interfaces$Poly;-><init>()V

    return-void
.end method


# virtual methods
.method public area()D
    .registers 3

    .line 94
    const-wide/high16 v0, 0x3fe0000000000000L    # 0.5

    return-wide v0
.end method

.method public sides()I
    .registers 2

    .line 89
    const/4 v0, 0x3

    return v0
.end method
