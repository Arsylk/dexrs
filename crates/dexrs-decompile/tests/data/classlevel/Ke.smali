# Ke: a Kotlin enum with entry bodies as kotlinc writes them and R8 renames them (mobywatel's
# ct/h0): the entry classes Ke$a and Ke$b are named member classes (InnerClass name, static
# final) without ACC_ENUM, created as PLAIN (ordinal 0) and HTML (ordinal 1) through Ke's
# synthetic constructor taking Kotlin's DefaultConstructorMarker (null). Java can declare a
# subclass of an enum only as a constant body: they print as the constants' bodies.
.class public abstract enum Lt/Ke;
.super Ljava/lang/Enum;
.source "SourceFile"

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lt/Ke$a;,
        Lt/Ke$b;
    }
.end annotation

.field public static final enum a:Lt/Ke;
.field public static final enum b:Lt/Ke;
.field private static final synthetic c:[Lt/Ke;

.method static constructor <clinit>()V
    .registers 3
    new-instance v0, Lt/Ke$b;
    const-string v1, "PLAIN"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lt/Ke$b;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/Ke;->a:Lt/Ke;
    new-instance v0, Lt/Ke$a;
    const-string v1, "HTML"
    const/4 v2, 0x1
    invoke-direct {v0, v1, v2}, Lt/Ke$a;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/Ke;->b:Lt/Ke;
    invoke-static {}, Lt/Ke;->d()[Lt/Ke;
    move-result-object v0
    sput-object v0, Lt/Ke;->c:[Lt/Ke;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public synthetic constructor <init>(Ljava/lang/String;ILjava/lang/Object;)V
    .registers 4
    invoke-direct {p0, p1, p2}, Lt/Ke;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method private static final synthetic d()[Lt/Ke;
    .registers 3
    sget-object v0, Lt/Ke;->a:Lt/Ke;
    sget-object v1, Lt/Ke;->b:Lt/Ke;
    filled-new-array {v0, v1}, [Lt/Ke;
    move-result-object v2
    return-object v2
.end method

.method public abstract k()I
.end method
