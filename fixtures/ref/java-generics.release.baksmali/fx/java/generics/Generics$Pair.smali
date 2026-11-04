.class public Lfx/java/generics/Generics$Pair;
.super Lfx/java/generics/Generics$Box;
.source "Generics.java"

# interfaces
.implements Ljava/lang/Comparable;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/generics/Generics;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Pair"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<A::",
        "Ljava/lang/Comparable<",
        "TA;>;B:",
        "Ljava/lang/Object;",
        ">",
        "Lfx/java/generics/Generics$Box<",
        "TA;>;",
        "Ljava/lang/Comparable<",
        "Lfx/java/generics/Generics$Pair<",
        "TA;TB;>;>;"
    }
.end annotation


# instance fields
.field public final second:Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "TB;"
        }
    .end annotation
.end field


# direct methods
.method public constructor <init>(Ljava/lang/Comparable;Ljava/lang/Object;)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "first",
            "second"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TA;TB;)V"
        }
    .end annotation

    .line 45
    invoke-direct {p0, p1}, Lfx/java/generics/Generics$Box;-><init>(Ljava/lang/Object;)V

    .line 46
    iput-object p2, p0, Lfx/java/generics/Generics$Pair;->second:Ljava/lang/Object;

    return-void
.end method


# virtual methods
.method public compareTo(Lfx/java/generics/Generics$Pair;)I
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
            "Lfx/java/generics/Generics$Pair<",
            "TA;TB;>;)I"
        }
    .end annotation

    .line 51
    invoke-virtual {p0}, Lfx/java/generics/Generics$Pair;->get()Ljava/lang/Object;

    move-result-object p0

    check-cast p0, Ljava/lang/Comparable;

    invoke-virtual {p1}, Lfx/java/generics/Generics$Pair;->get()Ljava/lang/Object;

    move-result-object p1

    check-cast p1, Ljava/lang/Comparable;

    invoke-interface {p0, p1}, Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I

    move-result p0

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

    .line 41
    check-cast p1, Lfx/java/generics/Generics$Pair;

    invoke-virtual {p0, p1}, Lfx/java/generics/Generics$Pair;->compareTo(Lfx/java/generics/Generics$Pair;)I

    move-result p0

    return p0
.end method
