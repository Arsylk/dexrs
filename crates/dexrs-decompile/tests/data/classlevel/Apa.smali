# Apa: R8's shape of hink's x2.a. <clinit> allocates the values array first and stores each
# constant into it right after creating it (`aput-object` after each `sput-object`); the
# array field carries R8's name `f`. The fallback's <clinit> drops the array, its element
# stores and the constants' locals together, and keeps the rest (the counter store).
.class public final enum Lt/Apa;
.super Ljava/lang/Enum;
.source "SourceFile"

.field public static final enum c:Lt/Apa;
.field public static final enum d:Lt/Apa;
.field public static final enum e:Lt/Apa;
.field public static final synthetic f:[Lt/Apa;
.field public static g:I

.method static constructor <clinit>()V
    .registers 4
    const/4 v0, 0x3
    new-array v0, v0, [Lt/Apa;
    new-instance v1, Lt/Apa;
    const-string v2, "GALLERY"
    const/4 v3, 0x0
    invoke-direct {v1, v2, v3}, Lt/Apa;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lt/Apa;->c:Lt/Apa;
    aput-object v1, v0, v3
    new-instance v1, Lt/Apa;
    const-string v2, "CAMERA"
    const/4 v3, 0x1
    invoke-direct {v1, v2, v3}, Lt/Apa;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lt/Apa;->d:Lt/Apa;
    aput-object v1, v0, v3
    new-instance v1, Lt/Apa;
    const-string v2, "BOTH"
    const/4 v3, 0x2
    invoke-direct {v1, v2, v3}, Lt/Apa;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lt/Apa;->e:Lt/Apa;
    aput-object v1, v0, v3
    sput-object v0, Lt/Apa;->f:[Lt/Apa;
    const/16 v1, 0x2a
    sput v1, Lt/Apa;->g:I
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
