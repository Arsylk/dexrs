.class public Lfx/java/invoke/Invoke$Base;
.super Ljava/lang/Object;
.source "Invoke.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/invoke/Invoke;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Base"
.end annotation


# instance fields
.field protected v:I


# direct methods
.method public constructor <init>()V
    .registers 2

    const/4 v0, 0x1

    .line 20
    invoke-direct {p0, v0}, Lfx/java/invoke/Invoke$Base;-><init>(I)V

    return-void
.end method

.method public constructor <init>(I)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "v"
        }
    .end annotation

    .line 23
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 24
    iput p1, p0, Lfx/java/invoke/Invoke$Base;->v:I

    return-void
.end method

.method public constructor <init>(IJLjava/lang/Object;DILjava/lang/String;)V
    .registers 9
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e",
            "f"
        }
    .end annotation

    .line 27
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    long-to-int p2, p2

    add-int/2addr p1, p2

    double-to-int p2, p5

    add-int/2addr p1, p2

    add-int/2addr p1, p7

    .line 28
    invoke-virtual {p8}, Ljava/lang/String;->length()I

    move-result p2

    add-int/2addr p1, p2

    if-nez p4, :cond_0

    const/4 p2, 0x0

    goto :goto_0

    :cond_0
    const/4 p2, 0x1

    :goto_0
    add-int/2addr p1, p2

    iput p1, p0, Lfx/java/invoke/Invoke$Base;->v:I

    return-void
.end method

.method private secret()I
    .registers 1

    .line 44
    iget p0, p0, Lfx/java/invoke/Invoke$Base;->v:I

    mul-int/lit8 p0, p0, 0x7

    return p0
.end method

.method public static twice(I)I
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    mul-int/lit8 p0, p0, 0x2

    return p0
.end method


# virtual methods
.method public callSecret()I
    .registers 1

    .line 48
    invoke-direct {p0}, Lfx/java/invoke/Invoke$Base;->secret()I

    move-result p0

    return p0
.end method

.method public get()I
    .registers 1

    .line 32
    iget p0, p0, Lfx/java/invoke/Invoke$Base;->v:I

    return p0
.end method

.method public many(IJLjava/lang/Object;DILjava/lang/String;)I
    .registers 9
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e",
            "f"
        }
    .end annotation

    long-to-int p0, p2

    add-int/2addr p1, p0

    double-to-int p0, p5

    add-int/2addr p1, p0

    add-int/2addr p1, p7

    .line 40
    invoke-virtual {p8}, Ljava/lang/String;->length()I

    move-result p0

    add-int/2addr p1, p0

    if-nez p4, :cond_0

    const/4 p0, 0x0

    goto :goto_0

    :cond_0
    const/4 p0, 0x1

    :goto_0
    add-int/2addr p1, p0

    return p1
.end method
