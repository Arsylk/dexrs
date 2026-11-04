.class public interface abstract Lfx/java/interfaces/Interfaces$Source;
.super Ljava/lang/Object;
.source "Interfaces.java"

# interfaces
.implements Ljava/lang/Comparable;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/interfaces/Interfaces;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "Source"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T:",
        "Ljava/lang/Object;",
        ">",
        "Ljava/lang/Object;",
        "Ljava/lang/Comparable<",
        "Lfx/java/interfaces/Interfaces$Source<",
        "TT;>;>;"
    }
.end annotation


# virtual methods
.method public compareTo(Lfx/java/interfaces/Interfaces$Source;)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lfx/java/interfaces/Interfaces$Source<",
            "TT;>;)I"
        }
    .end annotation

    .line 124
    invoke-interface {p0}, Lfx/java/interfaces/Interfaces$Source;->get()Ljava/lang/Object;

    move-result-object p0

    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I

    move-result p0

    invoke-interface {p1}, Lfx/java/interfaces/Interfaces$Source;->get()Ljava/lang/Object;

    move-result-object p1

    invoke-virtual {p1}, Ljava/lang/Object;->hashCode()I

    move-result p1

    sub-int/2addr p0, p1

    return p0
.end method

.method public bridge synthetic compareTo(Ljava/lang/Object;)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x1000
        }
        names = {
            "o"
        }
    .end annotation

    .line 119
    check-cast p1, Lfx/java/interfaces/Interfaces$Source;

    invoke-interface {p0, p1}, Lfx/java/interfaces/Interfaces$Source;->compareTo(Lfx/java/interfaces/Interfaces$Source;)I

    move-result p0

    return p0
.end method

.method public abstract get()Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TT;"
        }
    .end annotation
.end method
