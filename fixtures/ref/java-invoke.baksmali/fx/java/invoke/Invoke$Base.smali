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

    .line 20
    const/4 v0, 0x1

    invoke-direct {p0, v0}, Lfx/java/invoke/Invoke$Base;-><init>(I)V

    .line 21
    return-void
.end method

.method public constructor <init>(I)V
    .registers 2
    .param p1, "v"    # I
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

    .line 25
    return-void
.end method

.method public constructor <init>(IJLjava/lang/Object;DILjava/lang/String;)V
    .registers 11
    .param p1, "a"    # I
    .param p2, "b"    # J
    .param p4, "c"    # Ljava/lang/Object;
    .param p5, "d"    # D
    .param p7, "e"    # I
    .param p8, "f"    # Ljava/lang/String;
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

    .line 28
    long-to-int v0, p2

    add-int/2addr v0, p1

    double-to-int v1, p5

    add-int/2addr v0, v1

    add-int/2addr v0, p7

    invoke-virtual {p8}, Ljava/lang/String;->length()I

    move-result v1

    add-int/2addr v0, v1

    if-nez p4, :cond_0

    const/4 v1, 0x0

    goto :goto_0

    :cond_0
    const/4 v1, 0x1

    :goto_0
    add-int/2addr v0, v1

    iput v0, p0, Lfx/java/invoke/Invoke$Base;->v:I

    .line 29
    return-void
.end method

.method private secret()I
    .registers 2

    .line 44
    iget v0, p0, Lfx/java/invoke/Invoke$Base;->v:I

    mul-int/lit8 v0, v0, 0x7

    return v0
.end method

.method public static twice(I)I
    .registers 2
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 36
    mul-int/lit8 v0, p0, 0x2

    return v0
.end method


# virtual methods
.method public callSecret()I
    .registers 2

    .line 48
    invoke-direct {p0}, Lfx/java/invoke/Invoke$Base;->secret()I

    move-result v0

    return v0
.end method

.method public get()I
    .registers 2

    .line 32
    iget v0, p0, Lfx/java/invoke/Invoke$Base;->v:I

    return v0
.end method

.method public many(IJLjava/lang/Object;DILjava/lang/String;)I
    .registers 11
    .param p1, "a"    # I
    .param p2, "b"    # J
    .param p4, "c"    # Ljava/lang/Object;
    .param p5, "d"    # D
    .param p7, "e"    # I
    .param p8, "f"    # Ljava/lang/String;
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

    .line 40
    long-to-int v0, p2

    add-int/2addr v0, p1

    double-to-int v1, p5

    add-int/2addr v0, v1

    add-int/2addr v0, p7

    invoke-virtual {p8}, Ljava/lang/String;->length()I

    move-result v1

    add-int/2addr v0, v1

    if-nez p4, :cond_0

    const/4 v1, 0x0

    goto :goto_0

    :cond_0
    const/4 v1, 0x1

    :goto_0
    add-int/2addr v0, v1

    return v0
.end method
