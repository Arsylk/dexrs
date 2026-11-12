.class public Lov/Sub;
.super Lov/Base;
.source "SourceFile"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 3
    invoke-direct {p0}, Lov/Base;-><init>()V

    return-void
.end method


# virtual methods
.method public code()I
    .registers 2

    const/16 v0, 0x9

    return v0
.end method
