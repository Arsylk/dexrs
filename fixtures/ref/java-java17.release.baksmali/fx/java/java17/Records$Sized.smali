.class public interface abstract Lfx/java/java17/Records$Sized;
.super Ljava/lang/Object;
.source "Records.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Records;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "Sized"
.end annotation


# virtual methods
.method public isEmpty()Z
    .registers 1

    .line 99
    invoke-interface {p0}, Lfx/java/java17/Records$Sized;->size()I

    move-result p0

    if-nez p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public abstract size()I
.end method
