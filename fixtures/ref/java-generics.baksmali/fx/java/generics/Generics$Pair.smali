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
    .local p0, "this":Lfx/java/generics/Generics$Pair;, "Lfx/java/generics/Generics$Pair<TA;TB;>;"
    .local p1, "first":Ljava/lang/Comparable;, "TA;"
    .local p2, "second":Ljava/lang/Object;, "TB;"
    invoke-direct {p0, p1}, Lfx/java/generics/Generics$Box;-><init>(Ljava/lang/Object;)V

    .line 46
    iput-object p2, p0, Lfx/java/generics/Generics$Pair;->second:Ljava/lang/Object;

    .line 47
    return-void
.end method


# virtual methods
.method public compareTo(Lfx/java/generics/Generics$Pair;)I
    .registers 4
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
    .local p0, "this":Lfx/java/generics/Generics$Pair;, "Lfx/java/generics/Generics$Pair<TA;TB;>;"
    .local p1, "o":Lfx/java/generics/Generics$Pair;, "Lfx/java/generics/Generics$Pair<TA;TB;>;"
    invoke-virtual {p0}, Lfx/java/generics/Generics$Pair;->get()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/Comparable;

    invoke-virtual {p1}, Lfx/java/generics/Generics$Pair;->get()Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/Comparable;

    invoke-interface {v0, v1}, Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I

    move-result v0

    return v0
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
    .local p0, "this":Lfx/java/generics/Generics$Pair;, "Lfx/java/generics/Generics$Pair<TA;TB;>;"
    check-cast p1, Lfx/java/generics/Generics$Pair;

    invoke-virtual {p0, p1}, Lfx/java/generics/Generics$Pair;->compareTo(Lfx/java/generics/Generics$Pair;)I

    move-result p1

    return p1
.end method
